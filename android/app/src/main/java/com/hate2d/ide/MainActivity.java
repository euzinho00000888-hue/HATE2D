package com.hate2d.ide;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.webkit.JavascriptInterface;
import android.webkit.ValueCallback;
import android.widget.Toast;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import android.os.Bundle;
import android.webkit.WebChromeClient;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;

/** Inicia o motor Rust e mostra a IDE num WebView. */
public class MainActivity extends Activity {
    private WebView web;
    private Process engine;
    private static final int PICK_FILES = 1;
    private static final int SAVE_GAME = 2;
    private ValueCallback<Uri[]> picker;
    private String exportUrl;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        web = new WebView(this);
        web.getSettings().setJavaScriptEnabled(true);
        web.setWebViewClient(new WebViewClient());
        web.getSettings().setMediaPlaybackRequiresUserGesture(false);
        // habilita prompt(), confirm() e o seletor de arquivos do botão Importar
        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                if (picker != null) picker.onReceiveValue(null);
                picker = callback;
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("*/*")
                        .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                startActivityForResult(intent, PICK_FILES);
                return true;
            }
        });
        web.addJavascriptInterface(new Bridge(), "HateAndroid");
        setContentView(web);
        startEngine();
    }

    private final class Bridge {
        @JavascriptInterface
        public void openUrl(String url) {
            if (!url.startsWith("http://") && !url.startsWith("https://") && !url.startsWith("mailto:")) return;
            runOnUiThread(() -> {
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
                } catch (android.content.ActivityNotFoundException e) {
                    Toast.makeText(MainActivity.this, "Nenhum app abre esse endereço", Toast.LENGTH_LONG).show();
                }
            });
        }

        @JavascriptInterface
        public void exportGame(String url) {
            if (!url.startsWith("http://127.0.0.1:")) return;
            runOnUiThread(() -> {
                exportUrl = url;
                startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("application/octet-stream")
                        .putExtra(Intent.EXTRA_TITLE, url.contains("fmt=love") ? "jogo.love" : "jogo.hate"), SAVE_GAME);
            });
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        boolean ok = result == RESULT_OK && data != null;
        if (request == PICK_FILES && picker != null) {
            Uri[] uris = null;
            if (ok && data.getClipData() != null) {
                uris = new Uri[data.getClipData().getItemCount()];
                for (int i = 0; i < uris.length; i++) uris[i] = data.getClipData().getItemAt(i).getUri();
            } else if (ok && data.getData() != null) {
                uris = new Uri[] {data.getData()};
            }
            picker.onReceiveValue(uris);
            picker = null;
        } else if (request == SAVE_GAME && ok && exportUrl != null) {
            saveGame(exportUrl, data.getData());
        }
    }

    private void saveGame(String url, Uri target) {
        new Thread(() -> {
            String message = "Jogo exportado";
            try {
                HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
                try (InputStream in = c.getInputStream(); OutputStream out = getContentResolver().openOutputStream(target)) {
                    byte[] buffer = new byte[65536];
                    int n;
                    while ((n = in.read(buffer)) > 0) out.write(buffer, 0, n);
                }
            } catch (IOException e) {
                message = "Falha ao exportar: " + e.getMessage();
            }
            String text = message;
            runOnUiThread(() -> Toast.makeText(this, text, Toast.LENGTH_LONG).show());
        }).start();
    }

    private void startEngine() {
        String bin = getApplicationInfo().nativeLibraryDir + "/libhate2d.so";
        String project = new File(getFilesDir(), "projeto").getAbsolutePath();
        try {
            engine = new ProcessBuilder(bin, project, "--no-open", "--watch-stdin")
                    .redirectErrorStream(true).start();
        } catch (IOException e) {
            showError(e.getMessage());
            return;
        }
        new Thread(() -> {
            StringBuilder output = new StringBuilder();
            boolean loaded = false;
            try (BufferedReader r = new BufferedReader(new InputStreamReader(engine.getInputStream()))) {
                String line;
                while ((line = r.readLine()) != null) {
                    if (!loaded && line.startsWith("HATE2D_URL=")) {
                        loaded = true;
                        String url = line.substring("HATE2D_URL=".length());
                        runOnUiThread(() -> web.loadUrl(url));
                    } else if (!loaded) {
                        output.append(line).append('\n');
                    }
                }
            } catch (IOException ignored) {
                // o processo foi encerrado
            }
            if (!loaded) showError(output.toString());
        }).start();
    }

    private void showError(String message) {
        runOnUiThread(() -> web.loadData("Falha ao iniciar o HATE2D: " + android.text.TextUtils.htmlEncode(message),
                "text/html; charset=utf-8", "utf-8"));
    }

    @Override
    protected void onPause() {
        web.evaluateJavascript("window.hateSave && window.hateSave()", null);
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (engine != null) engine.destroy();
        web.destroy();
        super.onDestroy();
    }
}
