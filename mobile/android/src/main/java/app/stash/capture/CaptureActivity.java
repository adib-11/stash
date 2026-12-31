package app.stash.capture;

import android.app.Activity;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.view.*;
import android.widget.*;

import java.io.*;
import java.net.URI;
import java.nio.ByteBuffer;
import java.util.*;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.regex.*;

public final class CaptureActivity extends Activity {
    private static final ExecutorService WORK = Executors.newSingleThreadExecutor();
    private static final int LIMIT = 12 * 1024 * 1024;
    private static final Pattern LINK = Pattern.compile("https?://[^\\s]+");
    private int ink, paper, canvas;
    private LinearLayout panel;
    private String token;
    private TextView message;

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private GradientDrawable rounded(int color) {
        GradientDrawable bg = new GradientDrawable();
        bg.setCornerRadius(dp(18));
        bg.setColor(color);
        return bg;
    }

    private void add(View view) {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.bottomMargin = dp(16);
        panel.addView(view, params);
    }

    private TextView label(String value, int size) {
        TextView t = new TextView(this);
        t.setTextColor(ink);
        t.setTextSize(size);
        if (size >= 22) t.setTypeface(Typeface.DEFAULT_BOLD);
        t.setText(value);
        add(t);
        return t;
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        token = state == null ? UUID.randomUUID().toString() : state.getString("token");
        boolean dark = (getResources().getConfiguration().uiMode &
                Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        setTheme(dark ? android.R.style.Theme_Material_NoActionBar :
                android.R.style.Theme_Material_Light_NoActionBar);
        ink = dark ? 0xfffff8f2 : 0xff171516;
        paper = dark ? 0xff282125 : Color.WHITE;
        canvas = dark ? 0xff191518 : 0xfffff5ec;

        ScrollView root = new ScrollView(this);
        root.setBackgroundColor(canvas);
        root.setFitsSystemWindows(true);
        root.setPadding(dp(16), dp(24), dp(16), dp(24));
        panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setBackground(rounded(paper));
        panel.setPadding(dp(20), dp(24), dp(20), dp(12));
        root.addView(panel);
        setContentView(root);
        boolean share = Intent.ACTION_SEND.equals(getIntent().getAction());
        label(share ? "Save to Stash" : "Recent saves", 26);
        message = label("Opening local inbox…", 16);
        WORK.execute(() -> load(share, state));
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        state.putString("token", token);
        EditText note = panel.findViewById(android.R.id.edit);
        if (note != null) state.putString("note", note.getText().toString());
        Spinner picker = panel.findViewById(android.R.id.list);
        if (picker != null) state.putString("selection", (String) picker.getSelectedItem());
        super.onSaveInstanceState(state);
    }

    private void collectionEditor() {
        EditText name = new EditText(this);
        name.setHint("New collection");
        name.setSingleLine();
        add(name);
        Button create = new Button(this);
        create.setText("Add local collection");
        create.setAllCaps(false);
        add(create);
        create.setOnClickListener(v -> {
            String value = name.getText().toString().trim();
            create.setEnabled(false);
            WORK.execute(() -> {
                try (Inbox db = new Inbox(getApplicationContext())) {
                    db.addCollection(value);
                    runOnUiThread(() -> {
                        name.setText("");
                        create.setEnabled(true);
                        message.setText("Added " + value + " to the share menu.");
                    });
                } catch (RuntimeException error) {
                    runOnUiThread(() -> {
                        create.setEnabled(true);
                        message.setText("Couldn’t add collection. Use a unique name up to 100 characters.");
                    });
                }
            });
        });
    }

    private void load(boolean share, Bundle state) {
        try (Inbox inbox = new Inbox(getApplicationContext())) {
            if (!share) {
                List<String> rows = inbox.recent();
                runOnUiThread(() -> {
                    message.setText(rows.isEmpty() ? "Share a link or photo to Stash to get started."
                            : "Saved on this device. Delivery is offline.");
                    collectionEditor();
                    for (String row : rows) label(row, 16);
                });
                return;
            }
            List<String> choices = inbox.collections();
            if (choices.isEmpty()) throw new IllegalStateException();
            Intent intent = getIntent();
            String type = intent.getType();
            if ("text/plain".equals(type)) {
                CharSequence text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
                if (text == null || text.length() > 32768) throw new IOException();
                String link = cleanLink(text);
                runOnUiThread(() -> form(choices, state, link, null, null));
            } else if (type != null && type.startsWith("image/")) {
                Uri uri = intent.getParcelableExtra(Intent.EXTRA_STREAM);
                if (uri == null || !"content".equals(uri.getScheme())) throw new IOException();
                byte[] bytes = readImage(uri);
                Bitmap preview = ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(bytes)),
                        (decoder, info, source) -> {
                            int side = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                            decoder.setTargetSampleSize(Math.max(1, (side + 639) / 640));
                        });
                runOnUiThread(() -> form(choices, state, null, bytes, preview));
            } else throw new IOException();
        } catch (IOException | RuntimeException failure) {
            runOnUiThread(() -> message.setText(share
                    ? "!  Couldn’t open share or inbox. Share one web link or image up to 12 MiB."
                    : "!  Couldn’t open the inbox. Reopen Stash to retry."));
        }
    }

    static String cleanLink(CharSequence text) throws IOException {
        Matcher match = LINK.matcher(text);
        if (!match.find()) throw new IOException();
        URI link = URI.create(match.group());
        if (link.getHost() == null || !link.getHost().contains(".")
                || link.getUserInfo() != null || match.find()) throw new IOException();
        Uri.Builder result = Uri.parse(link.toString()).buildUpon().clearQuery();
        if (link.getRawPath().isEmpty()) result.path("/");
        List<String> kept = new ArrayList<>();
        if (link.getRawQuery() != null) {
            for (String pair : link.getRawQuery().split("&")) {
                String key = Uri.decode(pair.split("=", 2)[0]);
                if (!key.startsWith("utm_") && !"fbclid".equals(key)
                        && !"gclid".equals(key) && !"mc_cid".equals(key) && !pair.isEmpty())
                    kept.add(pair);
            }
        }
        if (!kept.isEmpty()) result.encodedQuery(String.join("&", kept));
        return result.build().toString();
    }

    private byte[] readImage(Uri uri) throws IOException {
        try (InputStream stream = getContentResolver().openInputStream(uri);
             ByteArrayOutputStream data = new ByteArrayOutputStream()) {
            if (stream == null) throw new IOException();
            byte[] buffer = new byte[32768];
            int count;
            while ((count = stream.read(buffer)) != -1) {
                if (data.size() + count > LIMIT) throw new IOException();
                data.write(buffer, 0, count);
            }
            return data.toByteArray();
        }
    }

    private void form(List<String> choices, Bundle state, String url, byte[] bytes, Bitmap preview) {
        if (isDestroyed() || isFinishing()) return;
        message.setText("Local inbox · Delivery is offline");
        if (preview == null) {
            TextView link = label(url, 18);
            link.setBackground(rounded(canvas));
            link.setPadding(dp(14), dp(16), dp(14), dp(16));
        } else {
            ImageView image = new ImageView(this);
            image.setContentDescription("Shared image");
            image.setImageBitmap(preview);
            image.setAdjustViewBounds(true);
            image.setMaxHeight(dp(240));
            image.setBackground(rounded(canvas));
            image.setClipToOutline(true);
            add(image);
        }
        label("Collection", 16);
        Spinner picker = new Spinner(this);
        picker.setId(android.R.id.list);
        picker.setContentDescription("Collection");
        picker.setMinimumHeight(dp(48));
        List<String> names = new ArrayList<>(choices);
        if (names.contains("")) names.set(names.indexOf(""), "Inbox");
        picker.setAdapter(new ArrayAdapter<>(this, android.R.layout.simple_spinner_dropdown_item, names));
        if (state != null) picker.setSelection(Math.max(0, names.indexOf(state.getString("selection"))));
        add(picker);
        EditText note = new EditText(this);
        note.setId(android.R.id.edit);
        note.setHint("Optional note");
        note.setTextColor(ink);
        note.setMinLines(2);
        if (state != null) note.setText(state.getString("note"));
        add(note);
        Button save = new Button(this);
        save.setAllCaps(false);
        save.setText("Save to inbox");
        save.setTextColor(0xff171516);
        save.setBackground(rounded(0xffffda85));
        add(save);
        save.setOnClickListener(v -> {
            String collection = choices.get(picker.getSelectedItemPosition());
            String text = note.getText().toString();
            save.setEnabled(false);
            WORK.execute(() -> {
                try (Inbox inbox = new Inbox(getApplicationContext())) {
                    String result = inbox.save(token, collection, text, url, bytes);
                    runOnUiThread(() -> {
                        if (isDestroyed()) return;
                        Toast.makeText(this, result, Toast.LENGTH_LONG).show();
                        setResult(RESULT_OK);
                        finish();
                    });
                } catch (RuntimeException error) {
                    runOnUiThread(() -> {
                        message.setText("!  Save failed. Check storage and try again.");
                        save.setText("Retry save");
                        save.setEnabled(true);
                    });
                }
            });
        });
    }
}
