#pragma once

void audio_init(void);
void audio_exit(void);
void audio_play_click(void);            // short blip — tab switch
void audio_play_confirm(void);          // slightly lower tone — macro/action send
void audio_play_pomo_focus_done(void);  // 3-note rising chime — focus complete
void audio_play_pomo_break_done(void);  // 2-note descending chime — break complete
