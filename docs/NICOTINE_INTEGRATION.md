# Nicotine+ companion

For in-app accounts, search and transfers, see [the managed Soulseek runtime](SOULSEEK_RUNTIME.md). This page documents the legacy optional completion watcher for users who previously configured it.


1. Run a separate full Nicotine+ installation and keep sharing, searches, uploads, queueing and cancellation in that client.
2. In Aftertone, open **Settings → Sources** and select the completed download folder specified in Nicotine+. Choose the final folder instead of the incomplete folder.
3. Select authorized downloads in Nicotine+. Aftertone observes eligible files twice across its three-second reconciliation interval, verifies the container and metadata, and indexes valid files. Completed imports appear in both the library and Downloads.

The folder watcher works with no plugin and with the Nicotine+ checkout untouched. Aftertone displays recognized completed files. In-progress peer transfer details and cancellation remain in Nicotine+.

## Optional plugin

Copy the `aftertone_observer` plugin folder from `companion/nicotine/` into the external client’s user plugin directory and enable it in **Preferences → Plugins**. Copy the private inbox path from Aftertone Sources and paste it into the plugin settings. Keep the completed folder configured in Aftertone so it can restrict the paths that messages can reference.

The observer calls the documented `download_finished_notification` hook. It writes a bounded version 1 JSON message via an exclusive temporary file and an atomic rename. Only the message type and completed file path are sent. On Unix the inbox is mode 0700 and the plugin checks ownership. The inbox is inside the user application data directory on Windows. Aftertone rejects unknown fields, unknown versions, relative paths, and paths outside the authorized completed folder. No network listener is used. Folder reconciliation remains the source of truth. Duplicate completion signals are deduplicated by the library.

Soulseek rules require authorized downloads and full client participation. The observer adds no network actions. [Soulseek rules](https://www.slsknet.org/news/node/681)
