package build.mycelium.datalith.native.data

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import build.mycelium.datalith.native.workspace.CameraPosition
import build.mycelium.datalith.native.workspace.ListPosition
import build.mycelium.datalith.native.workspace.Place
import java.io.File
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * What this shell still keeps itself: where a visit was left, in its own encoding the core keeps
 * opaque. ← → and their limits, renames and relaunch are the core's (`history_rules`), and so are
 * search's recent files (`search_state_rules`).
 */
class PlaceTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun placesRoundTripAndAnythingElseIsTheTop() {
        val places =
            listOf(
                Place(camera = CameraPosition(-1.25f, 16f, 2.5f, false), view = "Graph"),
                Place(45, mapOf("rows" to ListPosition(8, 55)), view = "Table"),
                Place(lists = mapOf("column/\"Done\"" to ListPosition(2, 42)), page = 3, view = "Board"),
                Place(scroll = 1200),
                Place(view = "é view"),
            )
        for (place in places) assertEquals(place, Place.decode(place.encode()))
        for (other in listOf(null, "", "not json", "[1,2]", "{\"lists\": 3}"))
            assertEquals(Place(), Place.decode(other))
    }
}
