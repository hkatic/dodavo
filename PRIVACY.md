# Dodavo privacy policy

Effective 14 December 2026. This policy covers Dodavo on every system: Android, Windows, macOS and Linux.

Dodavo is made by Hrvoje Katić. Questions about this policy go to the project's issues on GitHub: https://github.com/hkatic/dodavo/issues.

## In short

Dodavo sends files directly from one device to another, end-to-end encrypted. The developer runs no server, and never receives your files, your recipients or anything else about you. Dodavo has no accounts, no analytics, no advertising and no tracking.

## What stays on your device

- Your Contact ID and the secret key that proves it is yours.
- Your name as you entered it, your recipients (their names and Contact IDs), the senders you blocked and your settings.
- The records of transfers that are under way, so that they can continue after a restart. Each one is deleted when its transfer ends, and what is left of an ended transfer after 30 days at most.
- What you receive, in the folder where Dodavo saves received items, and temporary copies of what you send, until the transfer no longer needs them.
- On Windows, on a Mac and on Linux, your chat conversations: the messages you wrote and received, with their times, until you delete a conversation or all of them.
- A log of what Dodavo did, `Dodavo.log`, for finding the cause when something goes wrong: the versions of Dodavo and of the system, the device's model, the course of transfers and chats, and the errors that came up. It holds no names of files, folders, people or devices, no paths, no chat messages, no Contact IDs and no IP addresses; the other person of a transfer appears under an alias that changes at every start. It is kept to about 2 MB, its oldest lines going first. It is sent only if you send it yourself (Help > Show Log File on Windows, Help > Show Log in Finder on a Mac, About Dodavo > Share log on Android), to whomever you choose.

Where this is kept: in Dodavo's own storage on Android, in `%APPDATA%\Dodavo` on Windows, in `~/Library/Application Support/Dodavo` on a Mac, and in `~/.local/share/Dodavo` on Linux. Nobody else receives any of it from Dodavo.

On Android, Android's own backup, if you have turned it on, includes your recipients, blocked senders and settings, but not your secret key, so a restored copy gets a new Contact ID, nor the log. Google keeps that backup under its own terms.

## What others receive

**The person you send to** receives, besides the item itself: your Contact ID, your name as you entered it, the item's name, size and dates, and the IP addresses of your device, which a direct connection needs. **The person who sends to you** receives your Contact ID, your device's IP addresses, and whether you accepted, declined or cancelled. A sender you blocked learns only that the offer was declined.

**The person you chat with** (on Windows, on a Mac and on Linux) receives your messages, your Contact ID, your name as you entered it, the IP addresses of your device and, unless you turn that off in Settings, that you are writing a message. Messages go directly to that person's device, end-to-end encrypted like files, and are kept there as they are on yours. Someone whose messages you do not accept learns only that.

**Devices on your local network** can see your Contact ID and the addresses of your device on that network, which Dodavo announces there (mDNS) so that devices nearby find each other.

**The servers of n0** (n0.computer), the makers of iroh, the networking library that Dodavo uses:

- Relay servers help two devices find a direct path, and pass data on when there is none. They see your device's IP address and Contact ID. What passes through them is end-to-end encrypted, so they cannot read it.
- A name server keeps, for each Contact ID, which relay server it can be reached through, so that others can find it. It can see the IP address of a device that publishes its Contact ID there or looks one up.

**DNS services** answer Dodavo's lookups, as they answer a web browser that looks for a website: the addresses of n0's servers, and where to reach the Contact ID that your device is connecting to. Dodavo asks the DNS servers that your system uses, usually those of your internet provider or of your network, and also the public DNS services of Cloudflare, Google and Quad9, so that it stays online when the system's are slow or do not answer. A service that is asked sees your device's IP address and what was asked for: the name of one of n0's servers, or the Contact ID that is looked up. These lookups are not always encrypted, so the networks that they pass through can see them too. Cloudflare, Google and Quad9 each handle what they receive under their own privacy policy.

## Updates

On Windows, macOS and Linux, Dodavo looks for a new version on GitHub once a day, unless you turn that off in Settings, and downloads it from GitHub when you choose to install it. GitHub sees your IP address, as it does for any download. On Linux, Dodavo is built on your computer when it is installed and when it is updated: for that, Rust's package tool downloads the libraries that Dodavo is made of from crates.io, which sees your IP address as well. On Android, Google Play installs the updates, and Dodavo does not look for them itself.

## Google Play

If you installed Dodavo from Google Play, Google may send the developer reports of crashes and of how well the app runs, if your device's settings allow it. Google collects them under its own privacy policy.

## Permissions on Android

- **Notifications**: to tell you about items that arrive and transfers that end while you are in another app.
- **Nearby devices** (local network, Android 17 and later): to find and connect to devices on your local network.
- **Files and media** (Android 8 to 10 only): to save received items in Download/Dodavo.
- **Network access, running in the foreground, starting at boot**: to send and receive, to keep a transfer running while Dodavo is in the background, and, with Receive in the background turned on, to be ready to receive after the device restarts.

## Deleting your data

Uninstalling Dodavo on Android deletes everything in its own storage. On Windows and macOS, delete the folder named above after uninstalling. On Linux, the uninstaller asks whether to delete it. Received items stay where they were saved until you delete them. Nothing about you is kept anywhere else by the developer.

## Children

Dodavo is not directed at children.

## Changes

Changes to this policy are published in this file, with a new date at the top. Its history is in the project's repository.
