package com.tennovault.u45

import android.content.Context
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.inputmethod.InputMethodManager
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

class MainActivity : TauriActivity() {
  private lateinit var webViewRef: WebView

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    val root = findViewById<View>(android.R.id.content)
    root.setBackgroundColor(Color.parseColor("#f7faf9"))
    ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
      val sysBars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
      v.setPadding(sysBars.left, sysBars.top, sysBars.right, sysBars.bottom)
      insets
    }

    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = true
    controller.isAppearanceLightNavigationBars = true
    @Suppress("DEPRECATION")
    run {
      window.statusBarColor = Color.parseColor("#f7faf9")
      window.navigationBarColor = Color.parseColor("#f7faf9")
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      window.isNavigationBarContrastEnforced = false
      window.isStatusBarContrastEnforced = false
    }

    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val wv = if (this@MainActivity::webViewRef.isInitialized) webViewRef else null
        if (wv == null) {
          moveTaskToBack(true)
          return
        }
        val insets = ViewCompat.getRootWindowInsets(wv)
        if (insets != null && insets.isVisible(WindowInsetsCompat.Type.ime())) {
          val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
          imm.hideSoftInputFromWindow(wv.windowToken, 0)
          return
        }
        wv.evaluateJavascript(BACK_HANDLER_JS) { result ->
          if (result != null && result.contains("BACKGROUND_APP")) {
            moveTaskToBack(true)
          }
        }
      }
    })
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webViewRef = webView
  }

  companion object {
    private val BACK_HANDLER_JS: String = """(function(){
  var dawn = document.getElementById('dawn');
  if (window.__TV_BOOT_ACTIVE__ && dawn && !dawn.hidden) { dawn.click(); return 'SKIP_SPLASH'; }
  var dlg = document.querySelector('dialog[open]');
  if (dlg) { try { dlg.close(); } catch(e) { var c=dlg.querySelector('button'); if(c)c.click(); } return 'CLOSE_DIALOG'; }
  var picker = document.getElementById('loadoutPickerBackdrop');
  if (picker && picker.classList.contains('open')) { var b=document.getElementById('btnCloseLoadoutPicker'); if(b)b.click(); return 'CLOSE_PICKER'; }
  var editBd = document.getElementById('editModalBackdrop');
  if (editBd && editBd.classList.contains('open')) {
    var guard = document.getElementById('dirtyGuard');
    if (guard && guard.classList.contains('show')) { document.getElementById('btnKeepEditing').click(); return 'KEEP_EDITING'; }
    var c = document.getElementById('btnCancelModal'); if(c)c.click(); return 'CANCEL_EDIT';
  }
  var scBd = document.getElementById('shortcutModalBackdrop');
  if (scBd && scBd.classList.contains('open')) { var cb=document.getElementById('btnCloseShortcuts'); if(cb)cb.click(); return 'CLOSE_SHORTCUTS'; }
  var tools = document.getElementById('tools');
  if (tools && !tools.hidden) { var more = document.getElementById('more'); if(more) more.click(); return 'CLOSE_MENU'; }
  if (document.body.dataset.view && document.body.dataset.view !== 'home') { var h=document.querySelector('.brand-home-btn'); if(h){ h.click(); return 'GO_HOME'; } }
  return 'BACKGROUND_APP';
})()"""
  }
}
