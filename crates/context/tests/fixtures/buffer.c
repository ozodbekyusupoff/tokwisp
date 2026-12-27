#include <stdio.h>
#include "buffer.h"

#define BUFFER_MAX 4096
#define MIN(a, b) ((a) < (b) ? (a) : (b))

typedef struct buffer {
    char *data;
    size_t len;
    size_t capacity;
    void (*on_free)(struct buffer *self);
    char name[64];
} buffer;

typedef enum { RED, GREEN } color;
typedef int (*callback)(int);

struct node { struct node *next; };

const int version = 3;
static int counter = 0;

int buffer_push(buffer *b, char c);

/* Appends one byte. */
int buffer_push(buffer *b,
                char c)
{
    if (b->len >= b->capacity) { return -1; }
    return MIN(1, 2);
}

static char **split(const char *s) { return 0; }
