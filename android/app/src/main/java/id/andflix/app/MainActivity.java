package id.andflix.app;

import android.app.NativeActivity;
import android.app.PictureInPictureParams;
import android.content.Context;
import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Rational;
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
 *
 * v0.2.1: Picture-in-Picture, audio focus, auto-resume setelah
 * onPause, bahasa subtitle mengikuti preferensi pengguna.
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
    /** Sedang memutar sebelum onPause/kehilangan audio focus: lanjutkan sendiri. */
    private boolean resumeWhenReady = false;
    private AudioManager audioManager;
    private AudioFocusRequest audioFocusRequest;
    private boolean hasAudioFocus = false;

    /** Diimplementasikan di Rust (libandflix.so). */
    public native void nativeOnPlayerEvent(int event, long positionMs, long durationMs, String message);

    private final AudioManager.OnAudioFocusChangeListener focusListener = change -> {
        if (player == null) return;
        switch (change) {
            case AudioManager.AUDIOFOCUS_LOSS:
                resumeWhenReady = false;
                player.pause();
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                resumeWhenReady = player.isPlaying();
                player.pause();
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK:
                player.setVolume(0.25f);
                break;
            case AudioManager.AUDIOFOCUS_GAIN:
                player.setVolume(1.0f);
                if (resumeWhenReady && isVideoVisible()) {
                    player.play();
                    resumeWhenReady = false;
                }
                break;
            default:
                break;
        }
    };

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
        audioManager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
    }

    private ExoPlayer ensurePlayer() {
        if (player == null) {
            player = new ExoPlayer.Builder(this)
                    .setHandleAudioBecomingNoisy(true)
                    .build();
            playerView.setPlayer(player);
            player.addListener(new Player.Listener() {
                @Override public void onPlaybackStateChanged(int state) {
                    if (state == Player.STATE_ENDED) {
                        resumeWhenReady = false;
                        report(EV_ENDED, "");
                    }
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

    private void requestAudioFocus() {
        if (audioManager == null) return;
        AudioAttributes attrs = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                .build();
        audioFocusRequest = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attrs)
                .setOnAudioFocusChangeListener(focusListener, main)
                .setWillPauseWhenDucked(false)
                .build();
        hasAudioFocus = audioManager.requestAudioFocus(audioFocusRequest)
                == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
    }

    private void abandonAudioFocus() {
        if (audioManager != null && audioFocusRequest != null && hasAudioFocus) {
            audioManager.abandonAudioFocusRequest(audioFocusRequest);
        }
        hasAudioFocus = false;
    }

    /**
     * Dipanggil dari Rust via JNI.
     * mime: application/dash+xml | application/x-mpegURL | video/mp4 (boleh kosong).
     * subtitleLang: kode bahasa subtitle terpilih dari preferensi (mis. "id"/"en").
     */
    public void playVideo(final String url, final String mime, final String subtitleUrl,
                          final String subtitleLang, final String title, final long startMs) {
        main.post(() -> {
            ExoPlayer p = ensurePlayer();
            MediaItem.Builder item = new MediaItem.Builder()
                    .setUri(Uri.parse(url))
                    .setMediaMetadata(new MediaMetadata.Builder().setTitle(title).build());
            if (mime != null && !mime.isEmpty()) item.setMimeType(mime);
            if (subtitleUrl != null && !subtitleUrl.isEmpty()) {
                String lang = (subtitleLang == null || subtitleLang.isEmpty()) ? "id" : subtitleLang;
                item.setSubtitleConfigurations(Collections.singletonList(
                        new MediaItem.SubtitleConfiguration.Builder(Uri.parse(subtitleUrl))
                                .setMimeType(MimeTypes.TEXT_VTT)
                                .setLanguage(lang)
                                .setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
                                .build()));
            }
            playerView.setVisibility(View.VISIBLE);
            playerView.bringToFront();
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
            setSystemBarsVisible(false);
            requestAudioFocus();
            resumeWhenReady = false;
            p.setVolume(1.0f);
            p.setMediaItem(item.build(), Math.max(0, startMs));
            p.prepare();
            p.play();
            main.removeCallbacks(ticker);
            tick = 0;
            main.post(ticker);
        });
    }

    public void pauseVideo() {
        main.post(() -> {
            resumeWhenReady = false;
            if (player != null) player.pause();
        });
    }
    public void resumeVideo() { main.post(() -> { if (player != null) player.play(); }); }
    public void seekVideo(final long ms) { main.post(() -> { if (player != null) player.seekTo(ms); }); }

    public void stopVideo() {
        main.post(() -> {
            report(EV_CLOSED, "");
            resumeWhenReady = false;
            if (player != null) { player.stop(); player.clearMediaItems(); }
            playerView.setVisibility(View.GONE);
            getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
            setSystemBarsVisible(true);
            abandonAudioFocus();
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
        if (Build.VERSION.SDK_INT >= 30) {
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

    // ---- Picture-in-Picture ----
    private boolean enterPipIfPlaying() {
        if (!isVideoVisible() || player == null || !player.isPlaying()) return false;
        if (Build.VERSION.SDK_INT < 26) return false;
        try {
            PictureInPictureParams.Builder b = new PictureInPictureParams.Builder()
                    .setAspectRatio(new Rational(16, 9));
            if (Build.VERSION.SDK_INT >= 31) b.setAutoEnterEnabled(true);
            return enterPictureInPictureMode(b.build());
        } catch (IllegalStateException | IllegalArgumentException e) {
            return false;
        }
    }

    @Override
    public void onUserLeaveHint() {
        super.onUserLeaveHint();
        enterPipIfPlaying();
    }

    @Override
    public void onPictureInPictureModeChanged(boolean isInPictureInPictureMode, Configuration newConfig) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig);
        if (playerView != null) {
            // Di PiP kontrol penuh tidak muat; sembunyikan, video tetap jalan.
            playerView.setUseController(!isInPictureInPictureMode);
        }
        if (!isInPictureInPictureMode && isVideoVisible()) {
            setSystemBarsVisible(false);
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
        // Di PiP video memang harus tetap jalan; jangan pause.
        if (Build.VERSION.SDK_INT >= 26 && isInPictureInPictureMode()) return;
        if (player != null && player.isPlaying()) {
            resumeWhenReady = true;
            player.pause();
            cachedPositionMs = Math.max(0, player.getCurrentPosition());
            report(EV_POSITION, "");
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        // Auto-resume: kembali dari background setelah onPause mem-pause.
        if (resumeWhenReady && player != null && isVideoVisible()) {
            requestAudioFocus();
            player.play();
            resumeWhenReady = false;
        }
    }

    @Override
    protected void onDestroy() {
        main.removeCallbacks(ticker);
        abandonAudioFocus();
        if (playerView != null) playerView.setPlayer(null);
        if (player != null) { player.release(); player = null; }
        super.onDestroy();
    }
}
