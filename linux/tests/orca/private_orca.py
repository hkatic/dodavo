#!/usr/bin/python3
"""Starts a second Orca for tests in an isolated session. Unlike /usr/bin/orca it does
not take the process name "orca" and does not look for other Orcas, so the user's own
screen reader and this one never see each other."""
import importlib.machinery, importlib.util, sys
loader = importlib.machinery.SourceFileLoader("orca_launcher", "/usr/bin/orca")
spec = importlib.util.spec_from_loader("orca_launcher", loader)
launcher = importlib.util.module_from_spec(spec)
loader.exec_module(launcher)
launcher.set_process_name = lambda name: False
launcher.other_orcas = lambda: []
sys.exit(launcher.main())
