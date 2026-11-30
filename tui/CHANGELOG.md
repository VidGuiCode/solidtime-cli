# Solidtime Dashboard changelog

## 0.2.4

This is the first combined release of the Solidtime CLI and dashboard.
Extract the archive for your platform, run `./install.sh`, and open the
dashboard with `solidtime dashboard`.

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

To update the dashboard, run the installer from the new dashboard archive.
`solidtime upgrade` continues to use the upstream CLI release channel.
