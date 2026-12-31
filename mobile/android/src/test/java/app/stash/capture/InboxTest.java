package app.stash.capture;

import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteException;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.SQLiteMode;

import static org.junit.Assert.*;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
@SQLiteMode(SQLiteMode.Mode.NATIVE)
public class InboxTest {
    @Test public void restartRetryAndRevocation() {
        Context context = RuntimeEnvironment.getApplication();
        String link = "https://example.test/";
        byte[] photo = {1, 2, 3};
        try (Inbox inbox = new Inbox(context)) {
            assertEquals("", inbox.collections().get(0));
            assertTrue(inbox.save("first", "", "read", link, null).contains("Queued"));
            inbox.save("second", "", "", null, photo);
        }
        try (Inbox inbox = new Inbox(context)) {
            inbox.save("first", "", "read", link, null);
            inbox.save("second", "", "", null, photo);
            assertEquals(2, inbox.recent().size());
            inbox.getWritableDatabase().execSQL("UPDATE writer SET revoked=1 WHERE singleton=1");
            assertThrows(SQLiteException.class, () -> inbox.save("third", "", "", link, null));
            assertTrue(inbox.recent().get(0).contains("revoked"));
            try (Cursor rows = inbox.getReadableDatabase().rawQuery(
                    "SELECT original FROM inbox WHERE token='second'", null)) {
                assertTrue(rows.moveToFirst());
                assertArrayEquals(photo, rows.getBlob(0));
            }
        }
    }
}
