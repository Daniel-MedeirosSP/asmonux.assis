package com.asmonux.assis

import android.os.Bundle
import android.system.Os
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // Expõe nativeLibraryDir ao Rust para executar libllama_server.so 100% offline (SELinux OK).
    try {
      Os.setenv("ASMONUX_NATIVE_LIB_DIR", applicationInfo.nativeLibraryDir, true)
    } catch (_: Throwable) {
    }
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }
}
