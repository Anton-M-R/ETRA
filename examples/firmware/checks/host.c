#include "levels.h"
#include <stdio.h>

int main(void)
{
    for (unsigned code = 0; code < 4096; ++code) {
        if (level_for_adc((uint16_t)code) != code / 512) {
            fprintf(stderr, "Incorrect bucket for %u\n", code);
            return 1;
        }
    }
    puts("4096 codes assigned to eight buckets");
    return 0;
}
