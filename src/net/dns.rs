//! Resilient DNS resolution for the iroh endpoint.
//!
//! `iroh`'s default resolver reads system nameservers once into a `OnceLock`
//! and uses `FallbackMode::Deferred`, where a silent primary nameserver times
//! out only after 6 s — longer than `iroh`'s own 3 s `DNS_TIMEOUT`, so the
//! public fallbacks are never reached. On Windows, stale or virtual-adapter
//! DNS servers (or an empty DNS list right after boot before DHCP finishes)
//! can therefore wedge the endpoint offline until a major interface change
//! calls `reset()`.
//!
//! This wrapper fixes both layers without giving up TXT lookups:
//! - Its inner `iroh::dns::DnsResolver` uses `FallbackMode::Eager`, so public
//!   UDP/DoH resolvers join happy-eyeballs style well inside `DNS_TIMEOUT`
//!   whenever a primary server stalls.
//! - For A/AAAA lookups (`lookup_ipv4`, `lookup_ipv6`), if the inner resolver
//!   fails or has not answered within [`OS_FALLBACK_DELAY`], it also races the
//!   operating system's own resolver (`std::net::ToSocketAddrs`, i.e.
//!   `getaddrinfo`), which always sees current DHCP/VPN/DoH/interface state
//!   and is bounded so offline timeouts cannot pile up blocking threads.

use std::{
    future::Future,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use iroh::dns::{BoxIter, DnsError, DnsResolver, FallbackMode, Resolver, TxtRecordData};
use tokio::sync::Semaphore;

/// How long the inner stub resolver gets before the OS resolver joins an
/// A/AAAA lookup. Healthy lookups (and cache hits) finish well before this.
const OS_FALLBACK_DELAY: Duration = Duration::from_millis(400);

/// Inner timeout passed to the wrapped `DnsResolver`; the outer `DnsResolver`
/// enforces the caller's actual timeout (usually 3 s) and cancels on `reset()`.
const INNER_TIMEOUT: Duration = Duration::from_secs(30);

/// Cap on concurrent blocking `getaddrinfo` calls so a hung OS DNS stack on
/// an offline host cannot saturate tokio's blocking thread pool.
fn os_permits() -> &'static Arc<Semaphore> {
    static PERMITS: std::sync::LazyLock<Arc<Semaphore>> =
        std::sync::LazyLock::new(|| Arc::new(Semaphore::new(8)));
    &PERMITS
}

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Builds Dodavo's DNS resolver for an iroh endpoint.
pub(crate) fn resolver() -> DnsResolver {
    DnsResolver::custom(ResilientResolver::new())
}

#[derive(Debug)]
struct ResilientResolver {
    inner: DnsResolver,
}

impl ResilientResolver {
    fn new() -> Self {
        let inner = DnsResolver::builder()
            .with_system_defaults()
            .with_fallback_mode(FallbackMode::Eager)
            .build();
        Self { inner }
    }
}

impl Resolver for ResilientResolver {
    fn lookup_ipv4(&self, host: String) -> BoxFuture<Result<BoxIter<Ipv4Addr>, DnsError>> {
        let inner = self.inner.clone();
        let inner_host = host.clone();
        let inner_fut = async move {
            let addrs = inner.lookup_ipv4(inner_host, INNER_TIMEOUT).await?;
            Ok(addrs
                .filter_map(|ip| match ip {
                    IpAddr::V4(v4) => Some(v4),
                    IpAddr::V6(_) => None,
                })
                .collect())
        };
        Box::pin(lookup_with_os(
            inner_fut,
            OS_FALLBACK_DELAY,
            move || os_lookup(host, |ip| match ip {
                IpAddr::V4(v4) => Some(v4),
                IpAddr::V6(_) => None,
            }),
        ))
    }

    fn lookup_ipv6(&self, host: String) -> BoxFuture<Result<BoxIter<Ipv6Addr>, DnsError>> {
        let inner = self.inner.clone();
        let inner_host = host.clone();
        let inner_fut = async move {
            let addrs = inner.lookup_ipv6(inner_host, INNER_TIMEOUT).await?;
            Ok(addrs
                .filter_map(|ip| match ip {
                    IpAddr::V6(v6) => Some(v6),
                    IpAddr::V4(_) => None,
                })
                .collect())
        };
        Box::pin(lookup_with_os(
            inner_fut,
            OS_FALLBACK_DELAY,
            move || os_lookup(host, |ip| match ip {
                IpAddr::V6(v6) => Some(v6),
                IpAddr::V4(_) => None,
            }),
        ))
    }

    fn lookup_txt(&self, host: String) -> BoxFuture<Result<BoxIter<TxtRecordData>, DnsError>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let records: Vec<TxtRecordData> =
                inner.lookup_txt(host, INNER_TIMEOUT).await?.collect();
            Ok(Box::new(records.into_iter()) as BoxIter<TxtRecordData>)
        })
    }

    fn clear_cache(&self) {
        self.inner.clear_cache();
    }

    fn reset(&self) -> Box<dyn Resolver> {
        self.inner.reset();
        Box::new(Self {
            inner: self.inner.clone(),
        })
    }
}

/// Resolves `host` via the operating system's resolver (`getaddrinfo`),
/// returning `None` if resolution fails, yields no addresses of the wanted
/// family, or all blocking lookup permits are already busy.
async fn os_lookup<T, F>(host: String, extract: F) -> Option<Vec<T>>
where
    T: Send + 'static,
    F: Fn(IpAddr) -> Option<T> + Send + 'static,
{
    let permit = os_permits().clone().try_acquire_owned().ok()?;
    let host = strip_trailing_dot(&host).to_string();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let Ok(iter) = (host.as_str(), 0u16).to_socket_addrs() else {
            return None;
        };
        let addrs: Vec<T> = iter.filter_map(|sa| extract(sa.ip())).collect();
        (!addrs.is_empty()).then_some(addrs)
    })
    .await
    .ok()
    .flatten()
}

fn strip_trailing_dot(host: &str) -> &str {
    host.strip_suffix('.').unwrap_or(host)
}

/// Runs `inner` first; if it fails or does not return a non-empty answer
/// within `delay`, also runs `start_os` and takes the first non-empty answer.
async fn lookup_with_os<T, E, InnerFut, StartOs, OsFut>(
    inner: InnerFut,
    delay: Duration,
    start_os: StartOs,
) -> Result<BoxIter<T>, E>
where
    T: Send + 'static,
    InnerFut: Future<Output = Result<Vec<T>, E>> + Send,
    StartOs: FnOnce() -> OsFut,
    OsFut: Future<Output = Option<Vec<T>>> + Send,
{
    tokio::pin!(inner);
    let wait = tokio::time::sleep(delay);
    tokio::pin!(wait);

    tokio::select! {
        biased;
        res = &mut inner => match res {
            Ok(addrs) => return Ok(Box::new(addrs.into_iter())),
            Err(err) => {
                if let Some(addrs) = start_os().await
                    && !addrs.is_empty()
                {
                    return Ok(Box::new(addrs.into_iter()));
                }
                return Err(err);
            }
        },
        () = &mut wait => {}
    }

    let os = start_os();
    tokio::pin!(os);
    tokio::select! {
        biased;
        res = &mut inner => match res {
            Ok(addrs) if !addrs.is_empty() => Ok(Box::new(addrs.into_iter())),
            other => {
                if let Some(addrs) = os.await
                    && !addrs.is_empty()
                {
                    return Ok(Box::new(addrs.into_iter()));
                }
                other.map(|addrs| Box::new(addrs.into_iter()) as BoxIter<T>)
            }
        },
        res = &mut os => match res {
            Some(addrs) if !addrs.is_empty() => Ok(Box::new(addrs.into_iter())),
            _ => inner
                .await
                .map(|addrs| Box::new(addrs.into_iter()) as BoxIter<T>),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[tokio::test]
    async fn fast_inner_skips_os_fallback() {
        let os_called = Arc::new(AtomicBool::new(false));
        let flag = os_called.clone();
        let res: Result<BoxIter<Ipv4Addr>, &'static str> = lookup_with_os(
            async { Ok(vec![Ipv4Addr::LOCALHOST]) },
            Duration::from_millis(200),
            move || {
                flag.store(true, Ordering::SeqCst);
                async { Some(vec![Ipv4Addr::new(1, 2, 3, 4)]) }
            },
        )
        .await;
        let addrs: Vec<_> = res.unwrap().collect();
        assert_eq!(addrs, vec![Ipv4Addr::LOCALHOST]);
        assert!(!os_called.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn fast_inner_nodata_skips_os_fallback() {
        let os_called = Arc::new(AtomicBool::new(false));
        let flag = os_called.clone();
        let res: Result<BoxIter<Ipv6Addr>, &'static str> = lookup_with_os(
            async { Ok(Vec::new()) },
            Duration::from_millis(200),
            move || {
                flag.store(true, Ordering::SeqCst);
                async { Some(vec![Ipv6Addr::LOCALHOST]) }
            },
        )
        .await;
        assert_eq!(res.unwrap().count(), 0);
        assert!(!os_called.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn failing_inner_uses_os_fallback_immediately() {
        let res: Result<BoxIter<Ipv4Addr>, &'static str> = lookup_with_os(
            async { Err("stub failed") },
            Duration::from_secs(10),
            || async { Some(vec![Ipv4Addr::new(10, 0, 0, 1)]) },
        )
        .await;
        let addrs: Vec<_> = res.unwrap().collect();
        assert_eq!(addrs, vec![Ipv4Addr::new(10, 0, 0, 1)]);
    }

    #[tokio::test]
    async fn stalled_inner_is_rescued_by_os_after_delay() {
        let res: Result<BoxIter<Ipv4Addr>, &'static str> = lookup_with_os(
            async {
                tokio::time::sleep(Duration::from_secs(10)).await;
                Err("timed out")
            },
            Duration::from_millis(20),
            || async { Some(vec![Ipv4Addr::new(192, 0, 2, 1)]) },
        )
        .await;
        let addrs: Vec<_> = res.unwrap().collect();
        assert_eq!(addrs, vec![Ipv4Addr::new(192, 0, 2, 1)]);
    }

    #[tokio::test]
    async fn failed_os_still_waits_for_slower_inner() {
        let res: Result<BoxIter<Ipv4Addr>, &'static str> = lookup_with_os(
            async {
                tokio::time::sleep(Duration::from_millis(60)).await;
                Ok(vec![Ipv4Addr::new(198, 51, 100, 1)])
            },
            Duration::from_millis(15),
            || async { None },
        )
        .await;
        let addrs: Vec<_> = res.unwrap().collect();
        assert_eq!(addrs, vec![Ipv4Addr::new(198, 51, 100, 1)]);
    }

    #[tokio::test]
    async fn both_failing_returns_inner_error() {
        let res: Result<BoxIter<Ipv4Addr>, &'static str> = lookup_with_os(
            async {
                tokio::time::sleep(Duration::from_millis(40)).await;
                Err("inner err")
            },
            Duration::from_millis(10),
            || async { None },
        )
        .await;
        assert_eq!(res.err(), Some("inner err"));
    }

    #[test]
    fn trailing_dot_is_stripped() {
        assert_eq!(
            strip_trailing_dot("euc1-1.relay.n0.iroh.link."),
            "euc1-1.relay.n0.iroh.link"
        );
        assert_eq!(strip_trailing_dot("localhost"), "localhost");
    }

    #[tokio::test]
    async fn os_lookup_resolves_localhost() {
        let res = os_lookup("localhost.".into(), |ip| match ip {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(_) => None,
        })
        .await;
        assert!(res.is_some_and(|v| v.contains(&Ipv4Addr::LOCALHOST)));
    }
}
