package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import build.mycelium.datalith.core.Function
import build.mycelium.datalith.core.Note
import build.mycelium.datalith.core.TextKey
import build.mycelium.datalith.core.openDocumentation
import build.mycelium.datalith.core.text

@Composable
fun DatalithApp() {
    var note by remember { mutableStateOf<Note?>(null) }
    fun perform(function: Function) {
        when (function) {
            Function.OPEN_DOCUMENTATION -> note = openDocumentation()
        }
    }
    MaterialTheme(colorScheme = colorScheme()) {
        Surface(Modifier.fillMaxSize()) {
            val current = note
            if (current == null) {
                FirstLaunch(::perform)
            } else {
                BackHandler { note = null }
                NoteScreen(current)
            }
        }
    }
}

/** The first launch: open a folder as a vault, or the documentation. */
@Composable
private fun FirstLaunch(perform: (Function) -> Unit) {
    Column(
        Modifier.fillMaxSize().safeDrawingPadding().padding(Tokens.space4),
        verticalArrangement = Arrangement.spacedBy(Tokens.space4),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Spacer(Modifier.weight(1f))
        Text(text(TextKey.APP_NAME), style = MaterialTheme.typography.displaySmall)
        Spacer(Modifier.weight(1f))
        // The primary button. Opening a folder arrives with the vault slice.
        Button(
            onClick = {},
            enabled = false,
            modifier = Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid),
        ) {
            Text(text(TextKey.OPEN_FOLDER), fontWeight = FontWeight.SemiBold)
        }
        // The design system's secondary button: `surface-sunken` (`pressed` while held), a `border`
        // outline and a `text` label.
        val colors = colors()
        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        OutlinedButton(
            onClick = { perform(Function.OPEN_DOCUMENTATION) },
            modifier = Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
                .testTag(Function.OPEN_DOCUMENTATION.name),
            colors = ButtonDefaults.outlinedButtonColors(
                containerColor = rgba(if (pressed) colors.pressed else colors.surfaceSunken),
                contentColor = rgba(colors.text),
            ),
            border = BorderStroke(Tokens.borderWidth, rgba(colors.border)),
            interactionSource = interaction,
        ) {
            Text(text(TextKey.OPEN_DOCUMENTATION), fontWeight = FontWeight.SemiBold)
        }
    }
}

/** A note, as plain text until the reader arrives. */
@Composable
private fun NoteScreen(note: Note) {
    Column(
        Modifier.fillMaxSize().safeDrawingPadding().verticalScroll(rememberScrollState()).padding(Tokens.space4),
        verticalArrangement = Arrangement.spacedBy(Tokens.space4),
    ) {
        Text(note.vault, style = MaterialTheme.typography.headlineSmall)
        Text(note.text, style = MaterialTheme.typography.bodyLarge)
    }
}
