# PEX – Plex EPG Explorer (portable)

## First launch on Windows

1. Extract the ZIP into a new folder where you have write access. Extract it fully before launching `pex.exe`. SQLite is included; you do not need to install SQLite or copy a config from another PC.
2. Double-click `pex.exe`. **Connect to Plex** opens when the guide has not been configured.
3. Choose **Browse...** and select your Plex server's `Plug-in Support/Databases` folder. For a NAS, you can paste a Windows network path such as `\\NAS\PlexMediaServer\AppData\Plex Media Server\Plug-in Support\Databases` and click **Find databases**. Connect/authenticate the share in File Explorer first if Windows requires credentials. Enter paths normally; no JSON escaping is needed in the app.
4. PEX lists `tv.plex.providers.epg.cloud*.db` guide databases. If several are listed, choose the one for your DVR guide. PEX also finds `com.plexapp.plugins.library.db` in the same folder.
5. When PEX finds a library, owned/HD and scheduled recording badges are enabled. Check **Guide only** if you just want listings. Click **Save and load guide**.

Plex DVR/EPG must be enabled on your server. No Plex token or TMDb key is needed. Poster downloads need internet access; listings and local caches remain usable without it.

Settings are saved automatically. PEX creates `db/` and `.pex_cache/` beside the executable. Keep this portable folder writable. Use **Connect to Plex** in the guide to change the connection later; saving is available after active scans and downloads finish.

## Browse film showings

The guide opens when listings are ready. Posters load in the background, and films without artwork still show their title and airtime. Your date range and filters determine which showing appears on each film’s card.

Select a film and expand **Other showings (N)** for the channel and UTC time of each additional airing. Programmes inherit their channel’s quality when Plex has no resolution for the showing. For example, **Sky Mix** shows **Airing SD** and **Sky Mix HD** shows **Airing HD**. PEX treats a named channel as SD by default, so your lineup doesn’t need to include “SD” in station names. **HD only** shows the HD airings.

**HD ↑** means an HD airing could replace an SD copy you own. PEX checks the file’s resolution first. If that is missing, it uses the source channel saved with that recording. If any matching copy is HD or has too little information to classify, the upgrade badge stays off.

Look for the red recording badge on each card and on the selected showing’s poster in **Details**. **REC** means the time and channel match a Plex booking. **REC?** means the time matches and the channel is still unclear. **Other REC** on a card points to a booking on another showing in the filtered guide. Expand **Other showings** to see its time and channel status. **Film REC** means Plex has a recording request for the film without a confirmed showing.

Plex can keep the original airtime after moving a one-off recording. If the guide and library still link the request to the film, **Film REC** stays visible during the showing, even after a refresh. PEX uses the guide’s end time or duration to clear the badge. **On air now** in Details refers to those guide times. To verify that Plex is recording, open **Live TV & DVR → DVR Schedule** in Plex.

For an owned film, expand **Owned Details** to see why PEX matched it and the title, year and file path Plex recorded. A matching Plex identifier takes priority, followed by a matching title and year. If the only title matches are a year earlier and a year later, PEX lists both. **Copy file path** copies the path as Plex sees it on the server.

## Optional film ratings

You can browse the guide without a ratings key. To fetch TMDb ratings, choose **Set up ratings…** on **Connect to Plex**. You can also choose **⭐ Rating** in a film’s details. If you have no saved key, PEX opens **TMDb ratings key**. Enter your personal TMDb v3 API key in the masked field and choose **Save key**. When opened from film details, saving resumes that film’s lookup.

Use **Advanced → Ratings key…** at any time to replace or remove the key. If TMDb rejects a key, choose **Change ratings key…** in the film’s details to correct it and retry. **Cancel** discards your edits. PEX saves the key in the active config alongside your connection settings.

## Refresh the owned library

In **Live library** mode, choose **Advanced → Refresh recordings** after booking or cancelling a recording. PEX reads the schedule pages and committed changes from the same Plex folder. The manual command can fall back to a full library refresh if the pages have moved. PEX also checks for schedule changes when starting with a recent library copy. An offline launch uses the last saved library copy.

If the share is temporarily unavailable, PEX keeps the current badges. Try again when the share is available. If **Advanced** says the update is too large for a quick check, choose **Refresh library database**.

Choose **Advanced → Refresh library database** to update films and recording badges. PEX can reuse the original database bytes in `db/plex_library.db-pex-base` and read just the active part of the SQLite write-ahead log (WAL). The cache takes about one extra library database of space. When the main file changes or Plex resets the log, PEX may need to read the main database again.

If Plex starts writing during the transfer, PEX limits the read to the file sizes it saw at the start and discards a copy that fails its consistency checks. When the live copy is unavailable, PEX keeps a usable previous mirror from the configured source. If there is no usable mirror, PEX looks for an existing, completed `com.plexapp.plugins.library.db-YYYY-MM-DD` backup alongside the live library. It tries the newest dates first and checks that each candidate is complete, stable and readable as a Plex library.

Open **Advanced → Library and recordings** to see which copy PEX used and when it last checked the schedule. Expand **Recent activity** for refresh details. A backup can predate new films, recording requests or cancellations. If the share is unavailable, you can keep browsing using the saved mirror or select **Guide only**.

Saved owned badges belong to the library that produced them. When you change libraries, the first successful scan fills in the new badges. After an upgrade, the next owned scan updates older badges using the recording’s resolution and source channel.

## Refresh from completed snapshots

If you already have completed Plex backups, you can use them directly. In **Connect to Plex**, select your guide, clear **Guide only**, choose **Completed snapshots**, and select the folder containing the backups. Enter the path as seen by the **computer running PEX**. It can be a local folder, a Windows UNC path, or a mounted share.

**Advanced → Refresh library database** checks that folder for a newer backup. PEX reuses the validated local mirror when the same backup is already installed. The backup date appears in **Advanced**. Use **Live library** to return to live copies. Both modes work with read-only access to the Plex files and store working data on the PEX computer.

## Existing portable installations

Close PEX and extract the new ZIP over your existing portable folder. Your saved `pex-config.json`, local databases and caches stay in place. If you are upgrading an older install with settings only in `config.json`, copy that file to `pex-config.json` before extracting. The ZIP replaces the starter `config.json`.

On the first launch after upgrading, connect to your Plex share so PEX can identify the sources of older guide and live-library copies. If the library is busy, PEX can use a completed dated backup. Otherwise, choose **Advanced → Refresh library database** when Plex is idle. After a successful copy, PEX can reuse it when the same source is offline.

If you tried the preview that connected directly to Plex, PEX removes its saved server address and token from the active, writable config on launch. Recording badges use your guide and library databases.

PEX searches for `PEX_CONFIG`, `pex-config.json` beside the executable, that filename in the current directory, `~/.pex-config.json`, then legacy `config.json` beside the executable/current directory. Local manually supplied `db/plex_epg.db` and `db/plex_library.db` remain supported. Existing configs do not require the new `guide_only` key.

Saving a connection or ratings key preserves other settings. PEX saves to `pex-config.json` when starting from the bundled or a legacy `config.json`. Your saved connection and key survive the next portable ZIP upgrade. Existing preferred/home configs are updated in place, and an explicit `PEX_CONFIG` destination is always honored. Malformed JSON is reported and must be repaired before saving; it is not overwritten. The bundled empty `config.json` starts the setup screen. Extract a preview or update into a separate folder to try it without changing your working installation.

## Optional configuration

| Key | Purpose |
| --- | --- |
| `plex_epg_db_source` | Live guide database path, filled in by setup. |
| `plex_library_db_source` | Live library database path, filled in by setup; optional. |
| `library_snapshot_dir` | Folder of completed library snapshots as seen by PEX. When set, owned refreshes use this folder. |
| `guide_only` | `true` skips the owned scan and recording badges, including existing library mirrors. Default `false`. |
| `cache_dir` | Cache location; relative paths resolve beside the executable. Default `.pex_cache`. |
| `tmdb_api_key` | Optional personal TMDb V3 key for on-demand ratings. |
| `log_level` | Logging level, default `info`. |

For manual JSON edits, escape Windows backslashes or use forward slashes. `config_example.windows` and `config_example.linux` contain examples. The app accepts UNC paths directly in the folder field.

## Troubleshooting

- If a NAS disconnects, choose **Advanced → Refresh path status** to recheck the sources, local mirrors and cache. The checks run in the background while you browse.
- **Folder cannot be read:** open the same share in File Explorer as the same Windows user, check permissions, and use **Find databases** again.
- **No guide databases found:** select the `Databases` folder itself and ensure Plex DVR/EPG has been configured.
- **Guide cannot load:** PEX returns to **Connect to Plex**, showing the error and a next action. Choose another guide when several are listed, or correct the saved file and use **Retry saved configuration**.
- If owned badges are missing, check **Library and recordings** in **Advanced**. Reconnect to Plex if needed, then choose **Refresh library database**. A backup may predate recent additions.
- **No films:** try a wider day range and clear filters. Your Plex guide may need refreshing on the server.
- **No posters:** check internet access. PEX requests JPEG, PNG and WebP artwork. A provider serving an unsupported format leaves the poster as a placeholder. Use **Advanced → Clear & rebuild poster cache** after downloads finish.

The portable bundle contains the executable, empty starter config, README, sample configs, LICENSE and NOTICE.

[Full project documentation](https://github.com/AnicetusCer/pex#readme)
