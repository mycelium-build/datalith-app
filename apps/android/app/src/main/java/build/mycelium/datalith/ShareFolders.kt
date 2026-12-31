package build.mycelium.datalith

import build.mycelium.datalith.core.*

internal class ShareFolders(folders: List<String>, inbox: List<String>) {
    private val available = folders.toSet()
    private val preferred = inbox.filter { it in available }
    private val defaults = preferred.ifEmpty { folders }
    val choices = (preferred + folders).distinct()

    fun selected(choice: String?, previous: String?): String {
        if (choice != null && choice in available) return choice
        return previous?.takeIf { it in defaults } ?: defaults.firstOrNull().orEmpty()
    }
}

internal class SafInbox(
    private val root: String,
    private val list: (String) -> Collection<Pair<String, DocumentInfo>>,
    private val read: (String) -> ByteArray,
    private val remember: ((String, String) -> Unit)? = null,
) : InboxSource {
    private val directories = mutableMapOf<String, Map<String, Pair<String, DocumentInfo>>>()

    private fun resolve(path: String): Pair<String, DocumentInfo>? {
        var parent = root
        val parts = path.split('/')
        val seen = mutableSetOf(root)
        for ((index, name) in parts.withIndex()) {
            val entries = directories.getOrPut(parent) { list(parent).associateBy { it.second.path } }
            val child = entries[name] ?: return null
            if (!child.second.available || !seen.add(child.first)) throw InboxException.Unavailable()
            remember?.invoke(parts.take(index + 1).joinToString("/"), child.first)
            if (index == parts.lastIndex) return child
            if (!child.second.folder) return null
            parent = child.first
        }
        return null
    }

    override fun readFoldersToml(path: String): ByteArray? {
        val (id, info) = resolve(path) ?: return null
        if (info.folder) throw InboxException.Unavailable()
        val data = read(id)
        if (info.sizeBytes?.let { it != data.size.toULong() } == true) throw InboxException.Unavailable()
        return data
    }

    override fun isFolder(path: String) = resolve(path)?.second?.folder == true

    fun quickInbox(
        preferred: String?,
        create: (String, Boolean, ByteArray) -> Unit,
        write: (String, ByteArray, ByteArray) -> Unit,
    ): String {
        val rules = ".datalith/folders.toml"
        val existing = readFoldersToml(rules)
        var missing: String? = null
        val inboxes = inboxFolders(object : InboxSource {
            override fun readFoldersToml(path: String) = existing
            override fun isFolder(path: String): Boolean {
                if (this@SafInbox.isFolder(path)) return true
                if (missing == null) missing = path
                return false
            }
        })
        if (inboxes.isNotEmpty()) return inboxes.firstOrNull { it == preferred } ?: inboxes.first()

        fun ensureDirectory(path: String) {
            var directory = ""
            for (name in path.split('/')) {
                directory = if (directory.isEmpty()) name else "$directory/$name"
                if (!isFolder(directory)) create(directory, true, byteArrayOf())
            }
        }
        missing?.let {
            ensureDirectory(it)
            return it
        }

        val folder = "Inbox"
        val updated = ensureInboxFoldersToml(existing, folder)
        ensureDirectory(folder)
        if (existing == null) {
            ensureDirectory(".datalith")
            create(rules, false, updated)
        } else {
            write(rules, existing, updated)
        }
        return folder
    }
}
