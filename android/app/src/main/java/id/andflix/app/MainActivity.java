package id.andflix.app;

import android.app.NativeActivity;
import android.content.pm.ActivityInfo;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.ui.PlayerView;

import java.util.Collections;

/**
 * NativeActivity Slint + overlay PlayerView (Media3/ExoPlayer).
 * super.onCreate() memasang SurfaceView Slint sebagai content view;
 * PlayerView ditambahkan di atasnya (addContentView) dan disembunyikan
 * saat tidak memutar, sehingga surface Slint tidak pernah dihancurkan.
 * Semua metode publik dipanggil dari Rust lewat JNI (thread bebas);
 * pekerjaan player selalu dipindah ke main thread.
 */
public class MainActivity extends NativeActivity {
    // Kode event untuk callback ke Rust.
    public static final int EV_POSITION = 1;
    public static final int EV_ENDED = 2;
    public static final int EV_ERROR = 3;
    public static final int EV_CLOSED = 4;

    private PlayerView playerView;
    private ExoPlayer player;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile long cachedPositionMs = 0;
    private volatile long cachedDurationMs = 0;
    private volatile boolean cachedPlaying = false;
    private int tick = 0;

    /** Diimplementasikan di Rust (libandflix.so). */
    public native void nativeOnPlayerEvent(int event, long positionMs, long durationMs, String message);

    private final Runnable ticker = new Runnable() {
        @Override public void run() {
            if (player != null) {
                cachedPositionMs = Math.max(0, player.getCurrentPosition());
                long d = player.getDuration();
                cachedDurationMs = d == C.TIME_UNSET ? 0 : Math.max(0, d);
                cachedPlaying = player.isPlaying();
                if (++tick % 5 == 0) report(EV_POSITION, "");
            }
            main.postDelayed(this, 1000);
        }
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState); // SurfaceView Slint terpasang di sini
        playerView = new PlayerView(this);
        playerView.setUseController(true);
        playerView.setShowBuffering(PlayerView.SHOW_BUFFERING_WHEN_PLAYING);
        playerView.setKeepContentOnPlayerReset(true);
        playerView.setVisibility(View.GONE);
        addContentView(playerView, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    private ExoPlayer ensurePlayer() {
        if (player == null) {
            player = new ExoPlayer.Builder(this).build();
            playerView.setPlayer(player);
            player.addListener(new Player.Listener() {
                @Override public void onPlaybackStateChanged(int state) {
                    if (state == Player.STATE_ENDED) report(EV_ENDED, "");
                }
                @Override public void onPlayerError(PlaybackException error) {
                    report(EV_ERROR, String.valueOf(error.getMessage()));
                }
            });
        }
        return player;
    }

    private void report(int event, String message) {
        try {
            nativeOnPlayerEvent(event, cachedPositionMs, cachedDurationMs, message);
        } catch (UnsatisfiedLinkError ignored) {
            // .so lama tanpa simbol callback; posisi tetap bisa di-poll dari Rust.
        }
    }

    /** Dipanggil dari Rust via JNI. mime: application/dash+xml | application/x-mpegURL | video/mp4 (boleh kosong). */
    public void playVideo(final String url, final String mime, final String subtitleUrl,
                          final String title, final long startMs) {
        main.post(() -> {
            ExoPlayer p = ensurePlayer();
            MediaItem.Builder item = new MediaItem.Builder()
                    .setUri(Uri.parse(url))
                    .setMediaMetadata(new MediaMetadata.Builder().setTitle(title).build());
            if (mime != null && !mime.isEmpty()) item.setMimeType(mime);
            if (subtitleUrl != null && !subtitleUrl.isEmpty()) {
                item.setSubtitleConfigurations(Collections.singletonList(
                        new MediaItem.SubtitleConfiguration.Builder(Uri.parse(subtitleUrl))
                                .setMimeType(MimeTypes.TEXT_VTT)
                                .setLanguage("id")
                                .setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
                                .build()));
            }
            playerView.setVisibility(View.VISIBLE);
            playerView.bringToFront();
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
            setSystemBarsVisible(false);
            p.setMediaItem(item.build(), Math.max(0, startMs));
            p.prepare();
            p.play();
            main.removeCallbacks(ticker);
            tick = 0;
            main.post(ticker);
        });
    }

    public void pauseVideo() { main.post(() -> { if (player != null) player.pause(); }); }
    public void resumeVideo() { main.post(() -> { if (player != null) player.play(); }); }
    public void seekVideo(final long ms) { main.post(() -> { if (player != null) player.seekTo(ms); }); }

    public void stopVideo() {
        main.post(() -> {
            report(EV_CLOSED, "");
            if (player != null) { player.stop(); player.clearMediaItems(); }
            playerView.setVisibility(View.GONE);
            getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
            setSystemBarsVisible(true);
            main.removeCallbacks(ticker);
            cachedPlaying = false;
        });
    }

    // Getter aman dipanggil dari thread Rust mana pun (baca cache volatile).
    public long getPositionMs() { return cachedPositionMs; }
    public long getDurationMs() { return cachedDurationMs; }
    public boolean isVideoPlaying() { return cachedPlaying; }
    public boolean isVideoVisible() { return playerView != null && playerView.getVisibility() == View.VISIBLE; }

    private void setSystemBarsVisible(boolean visible) {
        if (android.os.Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController c = getWindow().getInsetsController();
            if (c != null) {
                if (visible) c.show(WindowInsets.Type.systemBars());
                else {
                    c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                    c.hide(WindowInsets.Type.systemBars());
                }
            }
        } else {
            getWindow().getDecorView().setSystemUiVisibility(visible
                    ? View.SYSTEM_UI_FLAG_VISIBLE
                    : View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_FULLSCREEN
                      | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION);
        }
    }

    @Override
    public void onBackPressed() {
        if (isVideoVisible()) stopVideo();
        else super.onBackPressed();
    }

    @Override
    protected void onPause() {
        super.onPause();
        if (player != null && player.isPlaying()) {
            player.pause();
            cachedPositionMs = Math.max(0, player.getCurrentPosition());
            report(EV_POSITION, "");
        }
    }

    @Override
    protected void onDestroy() {
        main.removeCallbacks(ticker);
        if (playerView != null) playerView.setPlayer(null);
        if (player != null) { player.release(); player = null; }
        super.onDestroy();
    }
}
