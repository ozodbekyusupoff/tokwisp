# Privacy

TokWisp has no account, no telemetry and no server that receives your data. Everything it stores is in `~/.tokwisp` (or `$TOKWISP_HOME`) on your computer.

- **Network:** only `tokwisp update` connects to the internet, and only when you run it. It downloads from GitHub Releases. The install script and the `npx` launcher download the program from the same place.
- **Stored:** the full text of shortened results, for 14 days by default, with known credential formats replaced; token counts; notes that you or your agent saved; an index of projects where you used the code tools; your settings and their backups.
- **Never stored:** your prompts and the model's answers. From agent session logs TokWisp keeps token counts only.
- **Delete it:** `tokwisp cache clear`, `tokwisp memory clear` (notes of the current project), or everything with `tokwisp uninstall --purge`.

The website <https://tokwisp.web.app> runs its demo in your browser. Text you paste there is not sent anywhere. The site is hosted on Firebase Hosting, which processes the usual connection data, such as IP addresses, to deliver pages.

Details: [docs/guide/privacy.md](docs/guide/privacy.md).
