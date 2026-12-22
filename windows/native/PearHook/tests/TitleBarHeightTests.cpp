// Tests for MeasureTitleBarHeight (TitleBarHeight.h). Built and run by native\PearHook\test.ps1.
#include <cstdio>
#include <vector>
#include "../TitleBarHeight.h"

static int failures = 0;

// The height MeasureTitleBarHeight falls back to when no edge shows; different from every measured answer below, so a test can only
// pass on a real measurement.
static const int Fallback = 25;

static void Expect(const char* name, int actual, int expected)
{
    if (actual == expected) std::printf("PASS  %s\n", name);
    else { std::printf("FAIL  %s: expected %d, got %d\n", name, expected, actual); ++failures; }
}

static std::vector<unsigned char> Load(const char* path, size_t size)
{
    std::vector<unsigned char> data(size);
    FILE* f = nullptr;
    if (fopen_s(&f, path, "rb") != 0 || !f || std::fread(data.data(), 1, size, f) != size)
    {
        std::printf("FAIL  cannot read %s\n", path);
        ++failures;
    }
    if (f) std::fclose(f);
    return data;
}

int main(int argc, char** argv)
{
    const char* fixtures = argc > 1 ? argv[1] : "fixtures";
    char path[512];

    // Discord maximised at 100% (dark theme), read 2 pixels inside the strip's inner edge (strip on the right). Its title bar and the
    // page below are both black, split by a 1-pixel line on row 31, and the inbox and help icons cross two of the sampled columns.
    // The bar is the 31 rows above the line.
    std::snprintf(path, sizeof(path), "%s\\discord-maximized-57x60.bgra", fixtures);
    std::vector<unsigned char> discord = Load(path, 57 * 60 * 4);
    if (!discord.empty())
        Expect("Discord maximised: bar ends at the separator line, not at an icon",
            MeasureTitleBarHeight({ discord.data(), 57, 60, true }, 0, 1.0f, Fallback, false), 31);

    // A bar over a panel of another colour, with a 7-pixel-tall glyph in one sampled column: the bar ends where the panel starts,
    // on row 30.
    {
        const int w = 57, h = 60;
        std::vector<unsigned char> img(w * h * 4);
        for (int j = 0; j < h; ++j)
            for (int i = 0; i < w; ++i)
            {
                unsigned char v = j < 30 ? 32 : 60;
                if (i == 4 && j >= 12 && j < 19) v = 200;
                unsigned char* p = &img[(j * w + i) * 4];
                p[0] = p[1] = p[2] = v; p[3] = 255;
            }
        Expect("Panel of another colour: bar ends where the panel starts",
            MeasureTitleBarHeight({ img.data(), w, h, true }, 0, 1.0f, Fallback, false), 30);
    }

    // A maximised window with a normal window in front of it from row 19 down: the hook leaves those rows out of the block, because the
    // other window's top border would pass for the line under the bar. With no edge in the rows that are left, the fallback applies.
    {
        const int w = 57, h = 60;
        std::vector<unsigned char> img(w * h * 4);
        for (int j = 0; j < h; ++j)
            for (int i = 0; i < w; ++i)
            {
                unsigned char v = j < 19 ? 40 : (j == 19 ? 90 : 25);
                unsigned char* p = &img[(j * w + i) * 4];
                p[0] = p[1] = p[2] = v; p[3] = 255;
            }
        Expect("Block cut short where another window starts: fallback height",
            MeasureTitleBarHeight({ img.data(), w, 19, true }, 0, 1.0f, Fallback, false), Fallback);
    }

    // An empty block (the rows were all covered by another window): no crash, no read before the buffer, and the fallback applies.
    {
        unsigned char one[4] = { 0, 0, 0, 255 };
        const TitleBarPixels empty = { one, 57, 0, true };
        Expect("Empty block: pixel access stays inside the buffer", TitleBarPixel(empty, 3, 5) == one, 1);
        Expect("Empty block: fallback height", MeasureTitleBarHeight(empty, 0, 1.0f, Fallback, false), Fallback);
    }

    // The same bar at 125% and 150%: the edge row scales with the window, and the answer has to follow it.
    for (float s : { 1.25f, 1.5f })
    {
        const int w = (int)(56 * s) + 1, h = (int)(60 * s + 0.5f), edge = (int)(30 * s);
        std::vector<unsigned char> img(w * h * 4);
        for (int j = 0; j < h; ++j)
            for (int i = 0; i < w; ++i)
            {
                unsigned char v = j < edge ? 32 : 60;
                unsigned char* p = &img[(j * w + i) * 4];
                p[0] = p[1] = p[2] = v; p[3] = 255;
            }
        char name[96];
        std::snprintf(name, sizeof(name), "Scale %.2f: bar ends where the panel starts", s);
        Expect(name, MeasureTitleBarHeight({ img.data(), w, h, true }, 0, s, Fallback, false), edge);
    }

    std::printf(failures ? "\n%d test(s) failed\n" : "\nAll tests passed\n", failures);
    return failures ? 1 : 0;
}
