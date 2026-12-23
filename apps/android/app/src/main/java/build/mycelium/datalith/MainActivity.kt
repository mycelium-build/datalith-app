package build.mycelium.datalith

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import build.mycelium.datalith.core.start

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        start(filesDir.path)
        enableEdgeToEdge()
        setContent { DatalithApp(lifecycle) }
    }
}
