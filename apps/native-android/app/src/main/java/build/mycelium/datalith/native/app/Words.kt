package build.mycelium.datalith.native.app

import build.mycelium.datalith.core.ShellWords
import build.mycelium.datalith.core.shellWords
import java.util.Locale

/** The core's words for this shell's own chrome (`shell_words`), in the device's language. */
object Words {
    val shell: ShellWords by lazy { shellWords(Locale.getDefault().toLanguageTag()) }
}
