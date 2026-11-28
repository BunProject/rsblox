package dev.rsblox.client;

import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.widget.Toast;
import androidx.core.content.FileProvider;
import com.google.androidgamesdk.GameActivity;
import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

public final class MainActivity extends GameActivity {
    static {
        System.loadLibrary("rsblox");
    }

    public void exportLog(String text) {
        runOnUiThread(() -> {
            try {
                File directory = new File(getCacheDir(), "logs");
                if (!directory.isDirectory() && !directory.mkdirs()) {
                    throw new java.io.IOException("Cannot create export directory");
                }
                File file = new File(directory, "rsblox-log.txt");
                try (FileOutputStream stream = new FileOutputStream(file)) {
                    stream.write(text.getBytes(StandardCharsets.UTF_8));
                }
                Uri uri = FileProvider.getUriForFile(this, getPackageName() + ".logs", file);
                Intent intent = new Intent(Intent.ACTION_SEND);
                intent.setType("text/plain");
                intent.putExtra(Intent.EXTRA_STREAM, uri);
                intent.setClipData(ClipData.newRawUri("rsblox log", uri));
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivity(Intent.createChooser(intent, "Export log"));
            } catch (java.io.IOException | IllegalArgumentException | android.content.ActivityNotFoundException error) {
                Toast.makeText(this, "Could not export the log.", Toast.LENGTH_LONG).show();
            }
        });
    }
}
