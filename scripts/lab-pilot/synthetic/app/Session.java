package dev.example.preview;

import android.app.Application;
import android.os.Handler;
import android.os.Looper;
import android.database.sqlite.SQLiteDatabase;
import android.provider.Settings;
import android.webkit.WebView;
import java.io.BufferedReader;
import java.io.File;
import java.io.InputStream;
import java.io.FileReader;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.InetSocketAddress;
import java.net.Proxy;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.security.MessageDigest;
import java.util.Locale;
import org.json.JSONArray;
import org.json.JSONObject;

public final class Session extends Application {
    private final Handler main = new Handler(Looper.getMainLooper());
    private Preview view;
    private JSONObject model;
    private String errorMessage;
    private boolean busy;
    private WebView engine;
    private String session;
    private int price;
    private String state;
    boolean repeatSelection;
    private int selectionClicks;
    private final long started = System.currentTimeMillis();

    @Override public void onCreate() {
        super.onCreate();
        try (InputStream source = getAssets().open("preview.js")) {
            byte[] bytes = source.readAllBytes();
            engine = new WebView(this);
            engine.getSettings().setBlockNetworkLoads(true);
            engine.getSettings().setJavaScriptEnabled(true);
            engine.evaluateJavascript(new String(bytes,StandardCharsets.UTF_8), value -> {
                try {
                    JSONObject first = new JSONObject(value);
                    publish(bytes);
                    String saved = getSharedPreferences("preview",MODE_PRIVATE).getString("model",null);
                    if (saved == null) show(first);
                    else {
                        model = new JSONObject(saved);
                        display();
                    }
                } catch (Exception error) { fail(error); }
            });
        } catch (Exception error) { fail(error); }
    }

    private void publish(byte[] bytes) throws Exception {
        StringBuilder hash = new StringBuilder();
        for (byte b : MessageDigest.getInstance("SHA-256").digest(bytes)) hash.append(String.format(Locale.ROOT,"%02x",b));
        String stat;
        try (BufferedReader input = new BufferedReader(new FileReader("/proc/self/stat"))) { stat = input.readLine(); }
        String ticks = stat.substring(stat.lastIndexOf(')') + 2).split(" ")[19];
        String marker = android.os.Process.myPid() + " " + ticks + " " + hash + "\n";
        for (String name : new String[]{"beholder-startup-v1","beholder-bundle-v1"}) {
            File target = new File(getFilesDir(),name);
            if (target.exists() && name.equals("beholder-startup-v1")) continue;
            File tmp = new File(getFilesDir(),name + ".tmp");
            Files.write(tmp.toPath(),marker.getBytes(StandardCharsets.US_ASCII));
            Files.move(tmp.toPath(),target.toPath(),StandardCopyOption.ATOMIC_MOVE);
        }
    }

    private JSONObject request(String path, JSONObject data) throws Exception {
        return request(path,data,path.equals("preview") && data == null);
    }

    private JSONObject request(String path, JSONObject data, boolean retry) throws Exception {
        String address = Settings.Global.getString(getContentResolver(),Settings.Global.HTTP_PROXY);
        if (address == null || !address.matches("10[.]0[.]2[.]2:[0-9]{1,5}")) throw new IllegalStateException("Start in Lab");
        Proxy proxy = new Proxy(Proxy.Type.HTTP,new InetSocketAddress("10.0.2.2",Integer.parseInt(address.split(":")[1])));
        HttpURLConnection c = (HttpURLConnection) new URL("http://preview.test/" + path).openConnection(proxy);
        try {
            c.setConnectTimeout(5000);
            c.setReadTimeout(10000);
            c.setInstanceFollowRedirects(false);
            c.setUseCaches(false);
            c.setRequestProperty("Accept-Encoding","identity");
            boolean picture = path.endsWith(".png");
            if (picture && retry) c.setRequestProperty("If-None-Match","\"sample-v1\"");
            if ("preview".equals(path)) c.setRequestProperty("x-sample-clicks",Integer.toString(selectionClicks));
            if (session != null) c.setRequestProperty("x-sample-session",session);
            if (data != null) {
                c.setDoOutput(true);
                c.setRequestProperty("Content-Type","application/json");
                try (OutputStream out = c.getOutputStream()) { out.write(data.toString().getBytes(StandardCharsets.UTF_8)); }
            }
            int status = c.getResponseCode();
            if (picture) {
                if (status != (retry ? 304 : 200)) throw new IllegalStateException("Unexpected asset response");
                if (!retry) try (InputStream input = c.getInputStream()) { input.readAllBytes(); }
                return new JSONObject();
            }
            if (retry && status == 503) {
                c.disconnect();
                return request(path,null,false);
            }
            if (status != 200) throw new IllegalStateException(path + " HTTP " + status);
            try (InputStream input = c.getInputStream()) {
                return new JSONObject(new String(input.readAllBytes(),StandardCharsets.UTF_8));
            }
        } finally { c.disconnect(); }
    }

    private JSONObject step(int index) throws Exception {
        if (index == 1) {
            JSONObject result = request("session",null);
            session = result.getString("session");
            result.remove("session");
            JSONObject sync = request("sync",null);
            result.put("synced",sync.getBoolean("synced"));
            if (sync.optBoolean("assets")) {
                request("items/art.png",null,false);
                request("items/card.png",null,false);
                request("items/card.png",null,false);
                request("items/card.png",null,true);
            }
            result.put("item",request("items",null).getString("item"));
            JSONObject pricing = request("prices",null);
            price = pricing.getInt("price");
            state = pricing.optString("state","draft");
            repeatSelection = pricing.optBoolean("double");
            return result;
        }
        if (index == 2) {
            try (SQLiteDatabase db = openOrCreateDatabase("sample.db",MODE_PRIVATE,null)) {
                db.execSQL("CREATE TABLE items(state TEXT, price INTEGER)");
                db.execSQL("INSERT INTO items VALUES(?,?)",new Object[]{state,price});
                return new JSONObject().put("quantity",android.database.DatabaseUtils.queryNumEntries(db,"items"));
            }
        }
        return request("preview",null);
    }

    private void show(JSONObject model) {
        new Thread(() -> {
            try {
                JSONObject event = new JSONObject().put("event_type","screen_viewed").put("session_id",started)
                    .put("time",System.currentTimeMillis()).put("event_properties",new JSONObject().put("title",model.getString("screen")));
                request("events",new JSONObject().put("events",new JSONArray().put(event)));
                if ("Preview".equals(model.getString("screen")) &&
                    !getSharedPreferences("preview",MODE_PRIVATE).edit().putString("model",model.toString()).commit()) {
                    throw new IllegalStateException("Cannot save the preview");
                }
                main.post(() -> {
                    this.model = model;
                    busy = false;
                    display();
                });
            } catch (Exception error) { fail(error); }
        }).start();
    }


    void attach(Preview current) {
        view = current;
        display();
    }

    void detach(Preview current) {
        if (view == current) view = null;
    }

    private void display() {
        if (view == null) return;
        if (errorMessage != null) view.fail(errorMessage);
        else if (model != null && !busy) view.render(model);
    }

    void advance(int index) {
        if (index == 2) selectionClicks++;
        if (busy || errorMessage != null) return;
        busy = true;
        new Thread(() -> {
            try {
                JSONObject data = step(index);
                main.post(() -> engine.evaluateJavascript("advance(" + index + "," + data + ")",value -> {
                    try { show(new JSONObject(value)); } catch (Exception error) { fail(error); }
                }));
            } catch (Exception error) { fail(error); }
        }).start();
    }

    private void fail(Exception error) {
        android.util.Log.e("PreviewLab","Synthetic step failed",error);
        main.post(() -> {
            errorMessage = error.getClass().getSimpleName();
            display();
        });
    }
}
