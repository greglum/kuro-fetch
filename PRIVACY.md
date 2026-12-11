# Privacy

Kuro Fetch is a weekly planner that keeps your plan on your Mac. It has no account, no sign-up, no analytics, and no crash reporting. This page lists every case where your plan or other data leaves the app, and what you can turn off.

## What is stored on your Mac

- **Your plan.** Tasks, meetings copied from your calendar, goals, routines, Workback plans, weekly reflections, settings, and the activity history (who changed what, for Undo) live in one SQLite database: `~/Library/Application Support/com.greglum.kuro-fetch/kuro-fetch.db`, with its `-wal` and `-shm` working files next to it. The `KURO_FETCH_DB` environment variable points the app and the MCP server at a different file.
- **Backups.** Kuro Fetch copies the database into `~/Library/Application Support/com.greglum.kuro-fetch/backups/` shortly after launch, once a day while it runs, when you click **Back Up Now** in Settings, and before a restore. It keeps one daily backup for each of the last 7 days. Safety backups made before a restore (`kuro-fetch-pre-restore-*.db`) are never deleted automatically.
- **Preferences.** A few display choices, such as which calendars to read and a snoozed new-week reminder, are saved in `~/Library/Preferences/com.greglum.kuro-fetch.plist`. macOS keeps window positions there, and Sparkle keeps its update settings (`SU…` keys) there.
- **Older Weekmark data.** If Kuro Fetch finds a database from Weekmark, its earlier name, at `~/Library/Application Support/com.greglum.weekmark/weekmark.db`, it copies it once on first launch. It never changes the original.

Nothing above is uploaded anywhere by Kuro Fetch.

## Calendar

Calendar access is off until you turn it on. Kuro Fetch asks macOS for access only when you choose to sync your calendar or set it up in the **Calendar** section of Settings. Automatic sync is off by default. You can choose which calendars it reads.

When allowed, it reads events for the week you are viewing from the calendars on your Mac (Apple Calendar, plus any Google, Outlook, or iCloud accounts you added to macOS). For each event it reads the title, start and end time, whether it is all-day, whether it shows as busy or free, whether it was canceled, and whether you declined it. It copies that into your plan so you can plan around meetings. It also reads calendar and account names to show the calendar picker.

Kuro Fetch never creates, changes, or deletes calendar events.

To remove access, open **System Settings > Privacy & Security > Calendars** and turn off Kuro Fetch.

## Ask Kuro

Ask Kuro is optional. It runs only when you ask it for a plan, and it uses an AI app you choose from the ones installed on your Mac: Claude Code (`claude`), Codex (`codex`), Antigravity (`agy`), Grok Build (`grok`), or Ollama.

When you run it, Kuro Fetch sends that app:

- the week's start date, week objective, and daily hours target;
- your active goals (name and ID);
- every item in the week you are viewing, including the meeting titles and times copied from your calendar, notes, and weekend items, with each item's text, type, done state, time estimate, goal, and how many times it was carried over;
- each day's planned minutes and number of open tasks;
- items in that week that have been carried over at least twice;
- up to 40 items from your backlog;
- any extra instructions you type;
- if you turn them on in Ask Kuro, up to 12 previewed items from Obsidian or a connected tool, cut to 1,000 characters each and 8 KB in total.

Kuro Fetch passes this to the AI app on your Mac through standard input or a temporary file that it deletes after the run. That app then handles it under its own sign-in and its own privacy terms. Claude Code, Codex, Antigravity, and Grok Build usually send it to their company's online service.

With Ollama, Kuro Fetch connects only to Ollama at a loopback address on this Mac (`127.0.0.1`, `localhost`, or `::1`). It refuses any other address.

Ask Kuro shows every proposed change before saving anything.

When you open Ask Kuro or its settings, Kuro Fetch checks which AI apps are ready. It runs local status commands such as `claude --version`, `claude auth status`, and `codex login status`, and asks Ollama on this Mac for its model list. These checks send none of your plan.

## AI apps that read your plan (MCP)

Kuro Fetch includes an MCP server, `kuro-fetch-mcp`, inside the app. If you register it with an AI app such as Claude Desktop, Claude Code, Codex, Antigravity, or Grok Build, that app can start the server to read and change your plan in the database above. The server itself opens no network connections. The AI app decides what it sends to its own online service. Each change is labeled with the app that made it. Changes to tasks, goals, routines, and weekly reflections appear in the activity history and can be undone. Settings changes, marking a week reviewed, calendar and `.ics` imports, and saving or deleting a Workback plan are not recorded there and cannot be undone.

Nothing is registered until you run a setup command or edit the AI app's settings yourself. See [Uninstall](README.md#uninstall) to remove it.

## Connected Tools

Under **Settings > Connected Tools**, **Find Connected Tools** reads the MCP server lists that other apps keep in your home folder (Claude Code, Claude Desktop, Codex, Cursor, Gemini, and Antigravity). It runs only when you click it.

When you preview tasks from one of those tools, Kuro Fetch starts that tool's MCP server on your Mac the same way the other app would, using that app's saved settings. It calls only tools that look read-only, judged by the tool's own hints and its name, and asks you to confirm before it imports anything. That server may contact its own online service, under that service's terms. Kuro Fetch does not copy that tool's keys into your plan.

## Obsidian and exports

If you choose an Obsidian vault, Kuro Fetch reads notes in that folder to find tasks and writes weekly review files there when you export. JSON snapshots and other exports go only where you save them.

## Update checks

Kuro Fetch uses Sparkle to check for new versions. A check downloads `https://github.com/greglum/kuro-fetch/releases/latest/download/appcast.xml` from GitHub. GitHub sees that request, including your IP address and the app's name and version. Kuro Fetch asks before it turns on automatic checks, and **Kuro Fetch > Check for Updates…** checks at any time. If you install an update, Sparkle downloads the new disk image from GitHub and keeps its download in `~/Library/Caches/com.greglum.kuro-fetch`.

To stop automatic checks later, quit Kuro Fetch and run:

```sh
defaults write com.greglum.kuro-fetch SUEnableAutomaticChecks -bool false
```

## Questions

Open an issue at <https://github.com/greglum/kuro-fetch/issues>.
