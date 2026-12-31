package app.stash.capture;

import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;

import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

final class Inbox extends SQLiteOpenHelper {
    private final Context app;

    Inbox(Context context) {
        super(context, new File(context.getNoBackupFilesDir(), "captures.db").getPath(), null, 1);
        app = context;
    }

    @Override public void onConfigure(SQLiteDatabase db) {
        db.execSQL("PRAGMA synchronous=FULL");
    }

    @Override public void onCreate(SQLiteDatabase db) {
        // SQLiteOpenHelper owns the transaction and schema version. Each trigger
        // must be submitted intact, including its internal statement terminators.
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(
                app.getAssets().open("inbox.sql"), StandardCharsets.UTF_8))) {
            StringBuilder sql = new StringBuilder();
            boolean trigger = false;
            String line;
            while ((line = reader.readLine()) != null) {
                line = line.trim();
                if (line.isEmpty() || line.startsWith("--") || line.equals("BEGIN IMMEDIATE;")
                        || line.equals("COMMIT;") || line.equals("PRAGMA user_version = 1;")) continue;
                if (line.startsWith("CREATE TRIGGER ")) trigger = true;
                sql.append(line).append('\n');
                if (trigger ? line.equals("END;") : line.endsWith(";")) {
                    db.execSQL(sql.toString());
                    sql.setLength(0);
                    trigger = false;
                }
            }
            if (sql.length() != 0) throw new IOException("Incomplete schema");
        } catch (IOException error) {
            throw new IllegalStateException(error);
        }
        db.execSQL("INSERT INTO writer(singleton,library,device) VALUES(1,'local',?)",
                new Object[]{UUID.randomUUID().toString()});
        db.execSQL("INSERT INTO allowed VALUES('')");
    }

    @Override public void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion) {
        throw new IllegalStateException("Unknown inbox version");
    }

    void addCollection(String name) {
        if (name.isEmpty() || name.length() > 100 || name.equalsIgnoreCase("Inbox"))
            throw new IllegalArgumentException();
        getWritableDatabase().execSQL("INSERT INTO allowed(collection) VALUES(?)", new Object[]{name});
    }

    List<String> collections() {
        List<String> choices = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT collection FROM allowed ORDER BY collection", null)) {
            while (c.moveToNext()) choices.add(c.getString(0));
        }
        return choices;
    }

    List<String> recent() {
        List<String> rows = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT state,coalesce(url,'Image'),reason FROM inbox ORDER BY counter DESC LIMIT 50", null)) {
            while (c.moveToNext()) {
                rows.add(status(c.getString(0)) + (c.isNull(2) ? "" : " · " + c.getString(2))
                        + "\n" + c.getString(1));
            }
        }
        return rows;
    }

    private static String status(String state) {
        switch (state) {
            case "queued": return "◷  Queued";
            case "delivered": return "✓  Delivered";
            default: return "!  Failed";
        }
    }

    String save(String token, String collection, String note, String url, byte[] bytes) {
        SQLiteDatabase db = getWritableDatabase();
        db.beginTransaction();
        try {
            db.execSQL("INSERT INTO enqueue(token,collection,note,kind,url,original) VALUES(?,?,?,?,?,?)",
                    new Object[]{token, collection, note, url == null ? "image" : "link", url, bytes});
            try (Cursor c = db.rawQuery("SELECT state FROM inbox WHERE token=?", new String[]{token})) {
                if (!c.moveToFirst()) throw new IllegalStateException("Missing capture");
                String result = status(c.getString(0));
                db.setTransactionSuccessful();
                return result;
            }
        } finally {
            db.endTransaction();
        }
    }
}
