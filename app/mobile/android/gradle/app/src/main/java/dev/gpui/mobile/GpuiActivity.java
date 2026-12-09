package dev.gpui.mobile;

import android.os.Bundle;

/**
 * The note-app Android entry activity.
 *
 * The class name and package are load-bearing: the Rust side exports
 * {@code Java_dev_gpui_mobile_GpuiActivity_nativeIsInitialized}, which JNI
 * binds by that exact name. Keeping the name reuses that bridge instead of
 * reimplementing it; the body is trimmed to what this app needs.
 *
 * It extends {@link GpuiInputActivity} rather than {@code NativeActivity}
 * directly because the latter forwards raw key events only. Multistage IME
 * composition — how Android keyboards actually deliver typing — requires the
 * {@code InputConnection} that {@code GpuiInputActivity} installs, and typing
 * is the whole app.
 */
public class GpuiActivity extends GpuiInputActivity {

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
    }

    /**
     * Reports whether the Rust shell has finished initialising.
     *
     * Declared here because the Rust side exports the matching JNI symbol.
     */
    private static native boolean nativeIsInitialized();
}
