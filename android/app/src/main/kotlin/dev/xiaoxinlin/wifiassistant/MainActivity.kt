package dev.xiaoxinlin.wifiassistant

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.result.contract.ActivityResultContracts
import io.flutter.embedding.android.FlutterFragmentActivity
import io.flutter.embedding.engine.FlutterEngine

/**
 * The one activity of the app. It is a fragment activity only so that
 * `registerForActivityResult` is available: picking a picture or files and
 * asking for permissions go through it. Everything else the Dart side may
 * ask the system for lives in [PlatformPlugin].
 */
class MainActivity : FlutterFragmentActivity() {
    private var plugin: PlatformPlugin? = null
    private var pickedImage: ((Uri?) -> Unit)? = null
    private var pickedFiles: ((List<Uri>) -> Unit)? = null
    private var afterPermissions: (() -> Unit)? = null

    private val imagePicker = registerForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        pickedImage?.invoke(uri)
        pickedImage = null
    }

    private val filesPicker =
        registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
            pickedFiles?.invoke(uris)
            pickedFiles = null
        }

    private val permissionAsker =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            afterPermissions?.invoke()
            afterPermissions = null
        }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        plugin = PlatformPlugin(this).also { it.attach(flutterEngine) }
    }

    override fun onDestroy() {
        // Swiping the app away ends the watch with it: nothing would be left
        // to run it, and a service without one only fills the status bar.
        if (!isChangingConfigurations) WatchService.stop(this)
        plugin?.detach()
        plugin = null
        super.onDestroy()
    }

    /** Hands the picture the user picks to `done`, or null when they back out. */
    fun pickImage(done: (Uri?) -> Unit) {
        pickedImage = done
        imagePicker.launch("image/*")
    }

    /** Hands the files the user picks to `done`; empty when they back out. */
    fun pickFiles(done: (List<Uri>) -> Unit) {
        pickedFiles = done
        filesPicker.launch(arrayOf("*/*"))
    }

    /** Asks the user for `permissions`; `done` runs once they have answered. */
    fun requestPermissions(permissions: List<String>, done: () -> Unit) {
        afterPermissions = done
        permissionAsker.launch(permissions.toTypedArray())
    }

    /** Opens the app's page in the system settings; false when nothing could open it. */
    fun openAppSettings(): Boolean = try {
        val page = Uri.fromParts("package", packageName, null)
        startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, page))
        true
    } catch (e: ActivityNotFoundException) {
        false
    }
}
