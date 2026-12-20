// Compact SimHash vote kernel. No heap ownership crosses the C ABI.
#include <algorithm>
#include <cstddef>
#include <cstdint>

extern "C" int ak_simhash(std::uint64_t *hashes, std::size_t count,
                          std::uint64_t *result) {
    if (count < 24 || count > 4094) return 0;
    std::sort(hashes, hashes + count);
    std::int32_t votes[64] = {};
    std::size_t distinct = 0;
    for (std::size_t i = 0; i < count; ++i) {
        if (i != 0 && hashes[i] == hashes[i-1]) continue;
        ++distinct;
        for (unsigned bit = 0; bit < 64; ++bit) {
            votes[bit] += ((hashes[i] >> bit) & 1u) ? 1 : -1;
        }
    }
    if (distinct < 24) return 0;
    std::uint64_t bits = 0;
    for (unsigned bit = 0; bit < 64; ++bit)
        if (votes[bit] > 0) bits |= std::uint64_t(1) << bit;
    *result = bits;
    return 1;
}
