/* SPDX-License-Identifier: GPL-3.0-or-later */
package com.github.flxzt.rnote;

import android.view.InputDevice;
import android.view.MotionEvent;
import java.util.function.Consumer;

/** Deliver Android's time-ordered pen samples, including pressure, to GTK. */
public final class NotebookMotion {
    private NotebookMotion() {}

    public static void deliver(MotionEvent event, Consumer<MotionEvent> send) {
        try {
            int tool = event.getToolType(0);
            if (event.getPointerCount() == 1 &&
                    (tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER)) {
                // A digitizer can report a pen with a touchscreen source. GDK
                // selects the pen or touch gesture path using those source bits.
                event.setSource(InputDevice.SOURCE_STYLUS);
                if (event.getActionMasked() == MotionEvent.ACTION_MOVE && event.getHistorySize() > 0)
                    sendHistory(event, send);
            }
            send.accept(event);
        } finally {
            event.recycle();
        }
    }

    private static void sendHistory(MotionEvent event, Consumer<MotionEvent> send) {
        MotionEvent.PointerProperties[] props = { new MotionEvent.PointerProperties() };
        MotionEvent.PointerCoords[] coords = { new MotionEvent.PointerCoords() };
        event.getPointerProperties(0, props[0]);
        for (int i = 0; i < event.getHistorySize(); i++) {
            event.getHistoricalPointerCoords(0, i, coords[0]);
            MotionEvent sample = MotionEvent.obtain(event.getDownTime(), event.getHistoricalEventTime(i),
                MotionEvent.ACTION_MOVE, 1, props, coords, event.getMetaState(), event.getButtonState(),
                event.getXPrecision(), event.getYPrecision(), event.getDeviceId(), event.getEdgeFlags(),
                event.getSource(), event.getFlags());
            try {
                send.accept(sample);
            } finally {
                sample.recycle();
            }
        }
    }
}
