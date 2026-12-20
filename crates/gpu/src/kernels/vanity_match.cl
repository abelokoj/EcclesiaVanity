// On-GPU Ethereum vanity nibble filter supporting up to 32 independent (prefix, suffix) rule
// pairs (OR across pairs, AND within each pair) plus up to 8 `contains` patterns (OpenCL C 1.2).

#define MAX_PAIR_RULES        32
#define MAX_CONTAINS_PATTERNS 8
#define MAX_PATTERN_LEN       40

typedef struct {
    uchar prefix[MAX_PATTERN_LEN];
    uchar suffix[MAX_PATTERN_LEN];
    uint  prefix_len;
    uint  suffix_len;
} PairRule;

typedef struct {
    PairRule pairs[MAX_PAIR_RULES];
    uchar    contains[MAX_CONTAINS_PATTERNS * MAX_PATTERN_LEN];
    uchar    contains_lens[MAX_CONTAINS_PATTERNS];
    uint     pair_count;
    uint     contains_count;
    uint     contains_all;
    uint     _pad;
} FilterConfig;

static inline uchar addr_nibble(const uchar addr[20], uint idx) {
    uchar b = addr[idx >> 1];
    return ((idx & 1U) == 0U) ? (b >> 4) : (b & 0x0FU);
}

static inline int matches_pair_rule(const uchar addr[20], __constant const PairRule* rule) {
    uint pLen = rule->prefix_len;
    for (uint i = 0; i < pLen; i++) {
        if (addr_nibble(addr, i) != rule->prefix[i]) {
            return 0;
        }
    }

    uint sLen = rule->suffix_len;
    if (sLen > 0U) {
        uint start = 40U - sLen;
        for (uint i = 0; i < sLen; i++) {
            if (addr_nibble(addr, start + i) != rule->suffix[i]) {
                return 0;
            }
        }
    }
    return 1;
}

static inline int matches_filter(const uchar addr[20], __constant const FilterConfig* cfg) {
    uint numPairs = cfg->pair_count;
    if (numPairs > 0U) {
        int anyPair = 0;
        for (uint r = 0; r < numPairs; r++) {
            if (matches_pair_rule(addr, &cfg->pairs[r])) {
                anyPair = 1;
                break;
            }
        }
        if (!anyPair) {
            return 0;
        }
    }

    uint cCount = cfg->contains_count;
    if (cCount == 0U) {
        return 1;
    }

    uchar nibbles[40];
    for (int i = 0; i < 20; i++) {
        nibbles[i * 2]     = addr[i] >> 4;
        nibbles[i * 2 + 1] = addr[i] & 0x0FU;
    }

    uint requireAll = cfg->contains_all;
    for (uint p = 0; p < cCount; p++) {
        uint patLen = (uint)cfg->contains_lens[p];
        uint base = p * MAX_PATTERN_LEN;
        int found = 0;
        if (patLen > 0U && patLen <= 40U) {
            uint limit = 40U - patLen;
            for (uint pos = 0; pos <= limit; pos++) {
                int eq = 1;
                for (uint k = 0; k < patLen; k++) {
                    if (nibbles[pos + k] != cfg->contains[base + k]) {
                        eq = 0;
                        break;
                    }
                }
                if (eq) {
                    found = 1;
                    break;
                }
            }
        }

        if (requireAll) {
            if (!found) {
                return 0;
            }
        } else {
            if (found) {
                return 1;
            }
        }
    }

    return requireAll ? 1 : 0;
}
