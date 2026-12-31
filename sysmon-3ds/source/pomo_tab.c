#include "graphics.h"
#include <stdio.h>

extern int g_pomodoro_seconds;
extern int g_pomodoro_total_seconds;
extern int g_pomodoro_active;
extern int g_pomodoro_preset_index;
extern int g_pomodoro_custom_minutes;
extern int g_pomodoro_phase;
extern int g_pomodoro_cycle;
extern int g_pomodoro_mute;

static const char *preset_label(int index)
{
    switch (index) {
    case 0: return "15 MIN";
    case 1: return "25 MIN";
    case 2: return "45 MIN";
    case 3: return "60 MIN";
    default: return "CUSTOM";
    }
}

static const char *phase_label(int phase)
{
    switch (phase) {
    case 1:  return "SHORT BREAK";
    case 2:  return "LONG BREAK";
    default: return "FOCUS";
    }
}

void graphics_draw_pomo_tab(float glow)
{
    const ThemeColors *tc = graphics_get_colors();
    C2D_Text textObj;
    char textStr[128];

    u32 phase_clr = (g_pomodoro_phase == 0) ? tc->amber : tc->cyan;
    graphics_draw_dynamic_text(&textObj, phase_label(g_pomodoro_phase), 24, 14, 0.60f, phase_clr);

    // Cycle indicator dots (1..4)
    for (int i = 0; i < 4; i++)
    {
        float dx = 192.0f + i * 16.0f;
        int filled = (i < g_pomodoro_cycle);
        C2D_DrawCircleSolid(dx, 24.0f, 0, 5.0f, filled ? phase_clr : tc->panelDim);
    }
    if (g_pomodoro_mute)
        graphics_draw_dynamic_text(&textObj, "MUTE", 214, 42, 0.36f, tc->danger);

    snprintf(textStr, sizeof(textStr), "%02d:%02d",
             g_pomodoro_seconds / 60, g_pomodoro_seconds % 60);
    graphics_draw_dynamic_text(&textObj, textStr, 70, 44, 1.45f, tc->text);

    // Progress bar
    {
        float frac = 0.0f;
        if (g_pomodoro_total_seconds > 0)
            frac = 1.0f - ((float)g_pomodoro_seconds / (float)g_pomodoro_total_seconds);
        if (frac < 0.0f) frac = 0.0f;
        if (frac > 1.0f) frac = 1.0f;
        u32 bar_clr = phase_clr;
        if (g_pomodoro_active)
        {
            u8 a = (u8)(150 + glow * 105);
            bar_clr = C2D_Color32(phase_clr & 0xFF, (phase_clr >> 8) & 0xFF, (phase_clr >> 16) & 0xFF, a);
        }
        graphics_draw_segmented_bar(24, 102, 216, 7, frac, bar_clr, 20);
    }

    graphics_draw_hud_panel(22, 118, 220, 44, tc->panel, phase_clr, 10);
    graphics_draw_dynamic_text(&textObj, "A: Start/Pause   Y: Reset", 32, 126, 0.39f, tc->textDim);
    snprintf(textStr, sizeof(textStr), "B: Skip Phase    X: %s", g_pomodoro_mute ? "Unmute" : "Mute");
    graphics_draw_dynamic_text(&textObj, textStr, 32, 142, 0.39f, tc->textDim);

    graphics_draw_hud_panel(22, 168, 220, 56, tc->panel, tc->cyan, 10);
    snprintf(textStr, sizeof(textStr), "PRESET  %s  (C%d/4)", preset_label(g_pomodoro_preset_index), g_pomodoro_cycle);
    graphics_draw_dynamic_text(&textObj, textStr, 32, 178, 0.40f, tc->text);
    if (g_pomodoro_preset_index == 4)
    {
        snprintf(textStr, sizeof(textStr), "CUSTOM  %d MIN", g_pomodoro_custom_minutes);
        graphics_draw_dynamic_text(&textObj, textStr, 32, 194, 0.39f, tc->textDim);
    }
    else
    {
        graphics_draw_dynamic_text(&textObj, "L/R: Change Focus Preset", 32, 194, 0.39f, tc->textDim);
    }
    graphics_draw_dynamic_text(&textObj, "D-UP/DOWN: Custom +/- 5m", 32, 209, 0.34f, tc->textDim);
}
