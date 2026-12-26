#ifndef INSCENE_H
#define INSCENE_H

#include <stddef.h>
#include <stdint.h>

void inscene_free(uint8_t *data, size_t length);

void *inscene_vision_open(const uint8_t *zip, size_t length, char *error, size_t capacity);
void inscene_vision_close(void *vision);

void *inscene_title_new(int64_t duration_ms, const uint8_t *people, size_t length);
void *inscene_title_load(const uint8_t *saved, size_t length);
void inscene_title_close(void *title);

int32_t inscene_title_portrait(void *title, void *vision, int32_t person, const uint8_t *jpeg, size_t length, char *error, size_t capacity);
int32_t inscene_title_frame(void *title, void *vision, int64_t time_ms, const uint8_t *jpeg, size_t length, char *error, size_t capacity);
int32_t inscene_title_solve(void *title);
int32_t inscene_title_fix(void *title, int64_t time_ms, int32_t person, int32_t actual);

uint8_t *inscene_title_timeline(const void *title, size_t *length);
uint8_t *inscene_title_document(const void *title, int64_t unix_seconds, size_t *length);
uint8_t *inscene_title_save(const void *title, size_t *length);

#endif
