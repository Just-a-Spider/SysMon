// audio.c — UI sound feedback & Pomodoro chimes via ndsp
// Synthesises short tones & multi-note chimes at runtime; zero ROMFS overhead.
// Requires dspfirm.cdc on SD card (or built-in DSP init) and ndsp in LIBS.

#include "audio.h"
#include <3ds.h>
#include <string.h>
#include <stdlib.h>
#include <math.h>

#define SAMPLE_RATE   22050
#define NUM_CHANNELS  1

#define CLICK_SAMPLES   ((SAMPLE_RATE * 60) / 1000)   // 60 ms
#define CONFIRM_SAMPLES ((SAMPLE_RATE * 80) / 1000)   // 80 ms

#define FOCUS_CHIME_SAMPLES ((SAMPLE_RATE * 720) / 1000) // 3 x 240 ms rising chime
#define BREAK_CHIME_SAMPLES ((SAMPLE_RATE * 480) / 1000) // 2 x 240 ms descending chime

static s16 *click_buf       = NULL;
static s16 *confirm_buf     = NULL;
static s16 *focus_chime_buf = NULL;
static s16 *break_chime_buf = NULL;

static ndspWaveBuf click_wb;
static ndspWaveBuf confirm_wb;
static ndspWaveBuf focus_chime_wb;
static ndspWaveBuf break_chime_wb;

static int audio_ok = 0;

static s16 *make_tone(int num_samples, float freq_hz)
{
    s16 *buf = (s16 *)linearAlloc(num_samples * sizeof(s16));
    if (!buf)
        return NULL;

    float half_period = (float)SAMPLE_RATE / (freq_hz * 2.0f);
    for (int i = 0; i < num_samples; i++)
    {
        int phase = (int)(i / half_period) & 1;
        buf[i] = phase ? 12000 : -12000;
    }
    return buf;
}

static s16 *make_chime_sequence(const float *freqs, int note_count, int note_ms, float amp)
{
    int note_samples = (SAMPLE_RATE * note_ms) / 1000;
    int total_samples = note_samples * note_count;
    s16 *buf = (s16 *)linearAlloc(total_samples * sizeof(s16));
    if (!buf)
        return NULL;

    const float two_pi = 6.2831853f;
    for (int n = 0; n < note_count; n++)
    {
        float freq = freqs[n];
        for (int i = 0; i < note_samples; i++)
        {
            float t = (float)i / (float)SAMPLE_RATE;
            float env = 1.0f;
            if (i < 120)
                env = (float)i / 120.0f; // soft attack
            else
            {
                float progress = (float)i / (float)note_samples;
                env = expf(-progress * 3.2f);
            }
            // Fundamental + soft 2nd harmonic for a bell-like chime
            float s = sinf(two_pi * freq * t) + 0.25f * sinf(two_pi * (freq * 2.0f) * t);
            float sample = s * (amp / 1.25f) * env;
            if (sample > 30000.0f) sample = 30000.0f;
            if (sample < -30000.0f) sample = -30000.0f;
            buf[n * note_samples + i] = (s16)sample;
        }
    }
    return buf;
}

void audio_init(void)
{
    if (ndspInit() != 0)
        return;

    ndspSetOutputMode(NDSP_OUTPUT_MONO);
    ndspChnReset(0);
    ndspChnSetInterp(0, NDSP_INTERP_LINEAR);
    ndspChnSetRate(0, (float)SAMPLE_RATE);
    ndspChnSetFormat(0, NDSP_FORMAT_MONO_PCM16);

    float mix[12] = {0};
    mix[0] = mix[1] = 1.0f;
    ndspChnSetMix(0, mix);

    static const float focus_notes[3] = {587.33f, 880.00f, 1174.66f}; // D5 -> A5 -> D6
    static const float break_notes[2] = {880.00f, 659.25f};           // A5 -> E5

    click_buf       = make_tone(CLICK_SAMPLES,   880.0f);
    confirm_buf     = make_tone(CONFIRM_SAMPLES, 440.0f);
    focus_chime_buf = make_chime_sequence(focus_notes, 3, 240, 20000.0f);
    break_chime_buf = make_chime_sequence(break_notes, 2, 240, 18000.0f);

    if (!click_buf || !confirm_buf || !focus_chime_buf || !break_chime_buf)
    {
        if (click_buf)       { linearFree(click_buf);       click_buf       = NULL; }
        if (confirm_buf)     { linearFree(confirm_buf);     confirm_buf     = NULL; }
        if (focus_chime_buf) { linearFree(focus_chime_buf); focus_chime_buf = NULL; }
        if (break_chime_buf) { linearFree(break_chime_buf); break_chime_buf = NULL; }
        ndspExit();
        return;
    }

    DSP_FlushDataCache(click_buf,       CLICK_SAMPLES       * sizeof(s16));
    DSP_FlushDataCache(confirm_buf,     CONFIRM_SAMPLES     * sizeof(s16));
    DSP_FlushDataCache(focus_chime_buf, FOCUS_CHIME_SAMPLES * sizeof(s16));
    DSP_FlushDataCache(break_chime_buf, BREAK_CHIME_SAMPLES * sizeof(s16));

    audio_ok = 1;
}

void audio_exit(void)
{
    if (!audio_ok)
        return;
    ndspExit();
    if (click_buf)       { linearFree(click_buf);       click_buf       = NULL; }
    if (confirm_buf)     { linearFree(confirm_buf);     confirm_buf     = NULL; }
    if (focus_chime_buf) { linearFree(focus_chime_buf); focus_chime_buf = NULL; }
    if (break_chime_buf) { linearFree(break_chime_buf); break_chime_buf = NULL; }
    audio_ok = 0;
}

static void play_buf(s16 *buf, int num_samples, ndspWaveBuf *wb)
{
    if (!audio_ok || !buf)
        return;

    ndspChnWaveBufClear(0);
    memset(wb, 0, sizeof(ndspWaveBuf));
    wb->data_vaddr = buf;
    wb->nsamples   = num_samples;
    wb->looping    = false;
    ndspChnWaveBufAdd(0, wb);
}

void audio_play_click(void)
{
    play_buf(click_buf, CLICK_SAMPLES, &click_wb);
}

void audio_play_confirm(void)
{
    play_buf(confirm_buf, CONFIRM_SAMPLES, &confirm_wb);
}

void audio_play_pomo_focus_done(void)
{
    play_buf(focus_chime_buf, FOCUS_CHIME_SAMPLES, &focus_chime_wb);
}

void audio_play_pomo_break_done(void)
{
    play_buf(break_chime_buf, BREAK_CHIME_SAMPLES, &break_chime_wb);
}
