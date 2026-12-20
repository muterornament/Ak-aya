/* Allocation-free PageRank contribution kernel. Rust owns all buffers. */
#include <stddef.h>
#include <stdint.h>

int ak_rank_accumulate(const uint32_t *pairs, size_t count,
                       const double *ranks, const uint32_t *degree,
                       double *next, size_t nodes) {
    if (count > 1024) return 0;
    for (size_t i = 0; i < count; ++i) {
        uint32_t from = pairs[2*i], to = pairs[2*i+1];
        if (from >= nodes || to >= nodes || degree[from] == 0)
            return 0;
        next[to] += 0.85 * ranks[from] / degree[from];
    }
    return 1;
}
