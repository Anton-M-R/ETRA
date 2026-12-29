#include "levels.h"

uint8_t level_for_adc(uint16_t code)
{
    return code >= 4096u ? 7u : (uint8_t)(code >> 9u);
}
