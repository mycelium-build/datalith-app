package build.mycelium.datalith.native.parity

import android.graphics.Bitmap
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.pixel

// The registry of DocumentBody (architecture §12.7): what the content area shows for each body the
// core describes. A new body fails this build until it is shown here.

/**
 * Where on screen the last double tap in reading landed, so the editor it opens keeps that line in
 * place (spec §5.2). Window coordinates; null once used.
 */
class TapAnchor {
    var windowY: Float? = null
}

/**
 * What the content area needs from the shell around it: the visit's scroll, the old image loader
 * (until S9C), where wide tables are (the drawer gesture leaves them alone), the note editor's
 * native widget (its text and commands are the core's, S3), and the screens not moved to the core
 * yet (todo lists until S5, Bases until S6, the image viewer until S9).
 */
class DocumentFrame(
    val scroll: ScrollState,
    val hold: build.mycelium.datalith.native.workspace.ScrollHold,
    val loadImage: suspend (String) -> Bitmap?,
    val tableBounds: (Int, Rect?) -> Unit,
    val anchor: TapAnchor,
    val editor: @Composable () -> Unit,
    val todo: @Composable () -> Unit,
    val base: @Composable () -> Unit,
    val image: @Composable () -> Unit,
)

/** The content of the file the core shows, or its empty state. */
@Composable
fun DocumentHost(
    view: DocumentView,
    frame: DocumentFrame,
    dispatch: (Action) -> Unit,
    modifier: Modifier = Modifier,
) {
    val content = ScreenContent.Document(view, frame)
    when (val body = view.body) {
        is DocumentBody.Empty -> ScreenHost(ScreenId.EMPTY, content, dispatch, modifier)
        // Read in a moment: nothing, rather than a flash of a spinner.
        DocumentBody.Loading -> Box(modifier.fillMaxSize())
        is DocumentBody.NoteReading -> ScreenHost(ScreenId.NOTE_READING, content, dispatch, modifier)
        is DocumentBody.NoteEditing -> ScreenHost(ScreenId.NOTE_EDITING, content, dispatch, modifier)
        DocumentBody.Todo -> frame.todo()
        DocumentBody.Base -> frame.base()
        DocumentBody.Image -> ScreenHost(ScreenId.IMAGE, content, dispatch, modifier)
        is DocumentBody.Unavailable ->
            Box(modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
                Text(body.text, color = colors.muted, fontFamily = pixel, fontSize = 13.sp)
            }
    }
}
