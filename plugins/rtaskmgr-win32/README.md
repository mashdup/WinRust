# Persistent CPU priority rules

Right-click a process in Processes or Details and choose **Always use priority**,
then Low, Below normal, Normal, Above normal, or High. The rule matches the
executable name, ignoring case, and applies to all matching instances on the next
refresh, including instances started later. Select a single executable; this menu
is unavailable for a mixed process tree or a protected system process.

On **Rules**, right-click the saved rule to change its priority, toggle
**Enabled**, or delete it. Selecting another priority for the same executable
updates its existing priority rule. An explicit priority overrides the older
CPU-threshold lowering rule for that executable. Notification rules still work.

Rules are saved in `%APPDATA%\rtaskmgr\settings.ini`. Existing CPU-threshold rules
remain readable and start enabled. Rules run while Task Manager is running,
including in the tray; enable **Closing the window minimizes to tray** in Settings
to keep them active after closing the window. Enforcement follows the refresh
cadence (about one second while visible or five seconds in the tray).

Disabling or deleting a rule stops further enforcement; it leaves the process's
current priority in place. Processes that cannot be queried or modified are
skipped and retried on later refreshes. **Times triggered** counts successful
priority changes, rather than every refresh.

This implements the persistent CPU-priority portion of #488. Path matching,
I/O and memory priorities, affinity, a service, and a driver are separate work.
