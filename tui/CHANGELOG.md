# Solidtime Dashboard changelog

## 0.2.4

This is the first combined release of the Solidtime CLI and dashboard.
On macOS and Linux, extract the archive, run `./install.sh`, and open the
dashboard with `solidtime dashboard`. On Windows x64, extract the portable
ZIP and run `.\solidtime.cmd dashboard` from the extracted folder.

- The footer groups timer controls on the left. Press `?` for the Views,
  Time, and Workspace menus.
- History supports selecting several entries for editing or deletion, with
  a preview before applying changes.
- Reports support date filters, project and task grouping, and drilling
  into the underlying entries. Totals refresh after changes in that view.
- Action forms offer an `F2` name picker. It keeps typed selections and
  limits task choices to the projects selected in the form.
- Projects and Accounts expose management actions for tasks, members,
  assignments, and invitations.

To update the dashboard, run the installer from the new archive on macOS
or Linux, or extract the new portable ZIP on Windows.
`solidtime upgrade` continues to use the upstream CLI release channel.
