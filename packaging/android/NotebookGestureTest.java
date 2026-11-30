/* SPDX-License-Identifier: GPL-3.0-or-later */
import android.os.SystemClock;
import android.os.Looper;
import android.view.InputDevice;
import android.view.InputEvent;
import android.view.MotionEvent;
import java.lang.reflect.Method;

/** Drive the emulator's Android input dispatcher with two concurrent contacts. */
public final class NotebookGestureTest {
    private final Object manager;
    private final Method inject;
    private final long down = SystemClock.uptimeMillis();
    private final MotionEvent.PointerProperties[] pointers = new MotionEvent.PointerProperties[2];
    private final MotionEvent.PointerCoords[] points = new MotionEvent.PointerCoords[2];

    private NotebookGestureTest() throws ReflectiveOperationException {
        Class<?> input = Class.forName("android.hardware.input.InputManagerGlobal");
        manager = input.getMethod("getInstance").invoke(null);
        inject = input.getMethod("injectInputEvent", InputEvent.class, int.class);
        for (int i = 0; i < 2; i++) {
            pointers[i] = new MotionEvent.PointerProperties();
            pointers[i].id = i;
            pointers[i].toolType = MotionEvent.TOOL_TYPE_FINGER;
            points[i] = new MotionEvent.PointerCoords();
            points[i].pressure = 1;
            points[i].size = 0.1f;
        }
    }

    private void send(int action, int count, double angle) throws ReflectiveOperationException {
        for (int i = 0; i < count; i++) {
            double radius = i == 0 ? -150 : 150;
            points[i].x = (float) (650 + radius * Math.cos(angle));
            points[i].y = (float) (850 + radius * Math.sin(angle));
        }
        MotionEvent event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, count,
            pointers, points, 0, 0, 1, 1, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, 0);
        try {
            if (!Boolean.TRUE.equals(inject.invoke(manager, event, 2)))
                throw new IllegalStateException("Android rejected input event " + action);
        } finally {
            event.recycle();
        }
    }

    public static void main(String[] args) throws Exception {
        Looper.prepareMainLooper();
        double end = Math.toRadians(Double.parseDouble(args[0]));
        NotebookGestureTest gesture = new NotebookGestureTest();
        gesture.send(MotionEvent.ACTION_DOWN, 1, 0);
        gesture.send(MotionEvent.ACTION_POINTER_DOWN | (1 << MotionEvent.ACTION_POINTER_INDEX_SHIFT), 2, 0);
        for (int i = 1; i <= 24; i++) {
            SystemClock.sleep(16);
            gesture.send(MotionEvent.ACTION_MOVE, 2, end * i / 24);
        }
        gesture.send(MotionEvent.ACTION_POINTER_UP | (1 << MotionEvent.ACTION_POINTER_INDEX_SHIFT), 2, end);
        gesture.send(MotionEvent.ACTION_UP, 1, end);
    }
}
