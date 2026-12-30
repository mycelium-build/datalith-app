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
) : InboxSource {
    private val directories = mutableMapOf<String, Map<String, Pair<String, DocumentInfo>>>()

    private fun resolve(path: String): Pair<String, DocumentInfo>? {
        var parent = root
        val parts = path.split('/')
        for ((index, name) in parts.withIndex()) {
            val entries = directories.getOrPut(parent) { list(parent).associateBy { it.second.path } }
            val child = entries[name] ?: return null
            if (!child.second.available) throw InboxException.Unavailable()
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
}
