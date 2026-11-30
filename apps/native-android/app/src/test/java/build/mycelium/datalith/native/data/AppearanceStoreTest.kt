package build.mycelium.datalith.native.data

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import java.io.File
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import uniffi.datalith_android_ffi.ThemeFamily
import uniffi.datalith_android_ffi.ThemeVariant

class AppearanceStoreTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun fontsAndSlotsSurviveReopeningTheStore() = runBlocking {
        val light = ThemeVariant("Sample Light", false, emptyMap(), emptyMap())
        val dark = ThemeVariant("Sample Dark", true, emptyMap(), emptyMap())
        val night = ThemeVariant("Night", true, emptyMap(), mapOf("code" to "Pixeloid Sans"))
        val catalog =
            listOf(
                ThemeFamily("Sample", listOf(light, dark), ""),
                ThemeFamily("Night", listOf(night), ""),
            )
        val file = File(folder.root, "settings.preferences_pb")
        suspend fun withStore(run: suspend AppearanceStore.() -> Unit) {
            val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
            try {
                val disk = PreferenceDataStoreFactory.create(scope = scope) { file }
                AppearanceStore(disk) { catalog }.run()
            } finally {
                scope.coroutineContext.job.cancelAndJoin()
            }
        }
        withStore {
            font(light, FontRole.Reading, Family.Serif)
            font(dark, FontRole.Reading, Family.Mono)
            mode(DisplayMode.Dark)
            apply(night)
            editing(true)
        }
        withStore {
            val s = appearance.first()
            assertEquals(DisplayMode.Dark, s.mode)
            assertTrue(openInEditor())
            assertEquals(night, s.slot(true))
            assertEquals(light, s.slot(false))
            assertEquals(Family.Serif, s.font(light, FontRole.Reading))
            assertEquals(Family.Mono, s.font(dark, FontRole.Reading))
            assertEquals(Family.Default, s.font(night, FontRole.Reading))
            assertEquals(Family.Pixel, s.font(night, FontRole.Code))
            applyFontsToAll(light)
        }
        withStore {
            val s = appearance.first()
            for (v in s.variants) {
                assertEquals(Family.Serif, s.font(v, FontRole.Reading))
                assertEquals(Family.Default, s.font(v, FontRole.Code))
            }
        }
    }
}
