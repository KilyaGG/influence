package com.influence.game

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.Window
import android.view.WindowInsets
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.widget.LinearLayout
import quad_native.QuadNative

private class QuadSurface(context: Context) :
    SurfaceView(context),
    View.OnTouchListener,
    View.OnKeyListener,
    SurfaceHolder.Callback {

    init {
        holder.addCallback(this)
        isFocusable = true
        isFocusableInTouchMode = true
        requestFocus()
        setOnTouchListener(this)
        setOnKeyListener(this)
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        QuadNative.surfaceOnSurfaceCreated(holder.surface)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        QuadNative.surfaceOnSurfaceDestroyed(holder.surface)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        QuadNative.surfaceOnSurfaceChanged(holder.surface, width, height)
    }

    override fun onTouch(v: View, event: MotionEvent): Boolean {
        val pointerCount = event.pointerCount
        when (event.actionMasked) {
            MotionEvent.ACTION_MOVE -> {
                for (i in 0 until pointerCount) {
                    QuadNative.surfaceOnTouch(
                        event.getPointerId(i),
                        0,
                        event.getX(i),
                        event.getY(i)
                    )
                }
            }
            MotionEvent.ACTION_UP -> {
                QuadNative.surfaceOnTouch(event.getPointerId(0), 1, event.getX(0), event.getY(0))
            }
            MotionEvent.ACTION_DOWN -> {
                QuadNative.surfaceOnTouch(event.getPointerId(0), 2, event.getX(0), event.getY(0))
            }
            MotionEvent.ACTION_POINTER_UP -> {
                val idx = event.actionIndex
                QuadNative.surfaceOnTouch(
                    event.getPointerId(idx),
                    1,
                    event.getX(idx),
                    event.getY(idx)
                )
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                val idx = event.actionIndex
                QuadNative.surfaceOnTouch(
                    event.getPointerId(idx),
                    2,
                    event.getX(idx),
                    event.getY(idx)
                )
            }
            MotionEvent.ACTION_CANCEL -> {
                for (i in 0 until pointerCount) {
                    QuadNative.surfaceOnTouch(
                        event.getPointerId(i),
                        3,
                        event.getX(i),
                        event.getY(i)
                    )
                }
            }
        }
        return true
    }

    override fun onKey(v: View, keyCode: Int, event: KeyEvent): Boolean {
        if (event.action == KeyEvent.ACTION_DOWN && keyCode != 0) {
            QuadNative.surfaceOnKeyDown(keyCode)
        }
        if (event.action == KeyEvent.ACTION_UP && keyCode != 0) {
            QuadNative.surfaceOnKeyUp(keyCode)
        }
        if (event.action == KeyEvent.ACTION_UP) {
            val ch = event.unicodeChar
            if (ch != 0) {
                QuadNative.surfaceOnCharacter(ch)
            }
        }
        return true
    }

    fun getNativeSurface(): Surface = holder.surface
}

private class ResizingLayout(context: Context) : LinearLayout(context) {
    init {
        setBackgroundColor(Color.BLACK)
        if (Build.VERSION.SDK_INT >= 30) {
            setOnApplyWindowInsetsListener { v, insets ->
                val sys = insets.getInsets(WindowInsets.Type.systemBars())
                v.setPadding(sys.left, sys.top, sys.right, sys.bottom)
                insets
            }
        }
    }
}

class MainActivity : Activity() {
    private lateinit var quadSurface: QuadSurface

    companion object {
        init {
            System.loadLibrary("influence_android")
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestWindowFeature(Window.FEATURE_NO_TITLE)

        quadSurface = QuadSurface(this)
        val layout = ResizingLayout(this)
        layout.addView(quadSurface)
        setContentView(layout)

        QuadNative.activityOnCreate(this)
        setFullScreen(true)
    }

    override fun onResume() {
        super.onResume()
        QuadNative.activityOnResume()
    }

    override fun onPause() {
        super.onPause()
        QuadNative.activityOnPause()
    }

    override fun onDestroy() {
        super.onDestroy()
        QuadNative.activityOnDestroy()
    }

    @Suppress("DEPRECATION")
    fun setFullScreen(fullscreen: Boolean) {
        runOnUiThread {
            if (fullscreen) {
                window.setFlags(
                    WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
                    WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
                )
                if (Build.VERSION.SDK_INT >= 30) {
                    window.setDecorFitsSystemWindows(false)
                } else {
                    window.decorView.systemUiVisibility = (
                        View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                            or View.SYSTEM_UI_FLAG_FULLSCREEN
                            or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                        )
                }
            }
        }
    }

    fun showKeyboard(show: Boolean) {
        runOnUiThread {
            val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
            if (show) {
                imm.showSoftInput(quadSurface, 0)
            } else {
                imm.hideSoftInputFromWindow(quadSurface.windowToken, 0)
            }
        }
    }

    fun getClipboardText(): String? {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val clip = clipboard.primaryClip ?: return null
        if (clip.itemCount < 1) return null
        return clip.getItemAt(0).text?.toString()
    }

    fun setClipboardText(text: String) {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboard.setPrimaryClip(ClipData.newPlainText("influence", text))
    }
}
