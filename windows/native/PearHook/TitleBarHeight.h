// How tall an app's title bar is, measured from the screen pixels next to PearUI's strip.
// A pure function over a block of pixels, so the hook and its tests (native\PearHook\tests) run the same code. It must stay free of the
// C runtime: PearHook64.dll is built with /NODEFAULTLIB.
#pragma once

// A block of screen pixels read next to the strip: top-down rows of 32-bit BGRA, `width` pixels wide and `rows` tall.
// `right`: the strip is on the right of the title bar, so the block was read with the strip's inner edge on its right side.
struct TitleBarPixels
{
    const unsigned char* bgra;
    int width, rows;
    bool right;
};

// A step in colour counts as an edge when the three colour channels differ by more than this in total.
constexpr int StepDelta = 12;

// The four columns the measure looks at: the one next to the strip (width - 1) and three further into the title bar, 18, 34 and 52 DIPs
// away from it. Glyphs and buttons in one column end the bar too early: the measure looks at four.
inline void TitleBarColumns(int width, float s, int out[4])
{
    out[0] = width - 1;
    out[1] = width - 1 - (int)(18 * s);
    out[2] = width - 1 - (int)(34 * s);
    out[3] = width - 1 - (int)(52 * s);
}

// Pixel (column c, row j) of the block; column width - 1 is the one next to the strip.
// The row is clamped into the block; an empty block (rows <= 0) gives its first pixel instead of reading before the buffer.
inline const unsigned char* TitleBarPixel(const TitleBarPixels& px, int c, int j)
{
    if (px.rows <= 0) return px.bgra;
    j = j < 0 ? 0 : (j >= px.rows ? px.rows - 1 : j);
    return px.bgra + (j * px.width + (px.right ? c : px.width - 1 - c)) * 4;
}

inline int TitleBarDelta(const unsigned char* a, const unsigned char* b)
{
    return (a[0] > b[0] ? a[0] - b[0] : b[0] - a[0]) + (a[1] > b[1] ? a[1] - b[1] : b[1] - a[1]) + (a[2] > b[2] ? a[2] - b[2] : b[2] - a[2]);
}

inline int ClampTitleBarHeight(int barH, float s, bool steam)
{
    int lo = (int)(20 * s), hi = (int)(48 * s);
    barH = barH < lo ? lo : (barH > hi ? hi : barH);
    // Steam's title bar and the row below it have the same colour, so no edge shows where the bar ends, and the measured height comes out
    // too short: the lower part of Steam's own button symbols stayed visible under the strip. Only Steam gets the height of its buttons.
    if (steam && barH < (int)(32 * s + 0.5f)) barH = (int)(32 * s + 0.5f);
    return barH;
}

// The title bar's height in pixels, from the top of the block.
// startRow: the first row that really is this window (PearUI's own menu bar can cover the top rows of a maximised window).
// s: the window's DPI scale. fallback: the height to use when no edge shows. steam: the window belongs to Steam (see below).
// The answer is clamped to 20..48 DIPs.
inline int MeasureTitleBarHeight(const TitleBarPixels& px, int startRow, float s, int fallback, bool steam)
{
    int columns[4];
    TitleBarColumns(px.width, s, columns);
    const int refRow = startRow + (int)(3 * s);
    const int firstRow = startRow + (int)(10 * s);
    // A line or a panel edge under the bar runs across all four columns on the same row; glyphs and buttons never do. This finds the end
    // of a bar that has the same colour as the page below it, split by a 1-pixel line (Discord), which the per-column test misses.
    for (int j = firstRow; j + 1 < px.rows; ++j)
    {
        bool across = true;
        for (int c : columns)
            if (TitleBarDelta(TitleBarPixel(px, c, j), TitleBarPixel(px, c, j + 1)) <= StepDelta
                || TitleBarDelta(TitleBarPixel(px, c, refRow), TitleBarPixel(px, c, j + 1)) <= StepDelta) { across = false; break; }
        if (across) return ClampTitleBarHeight(j + 1, s, steam);
    }
    // Where the title bar ends: going down a column, the first sudden step in colour that then stays (a gradient, such as a Mica title
    // bar, changes a little with every row and is not an edge). Glyphs and buttons in a column end the bar too early, so look at four
    // columns and take the tallest answer.
    int barH = 0;
    for (int c : columns)
    {
        int end = px.rows;
        // A sudden step that leaves the bar's colour for good. A 1-pixel border line between the bar and the panel below it (VS Code
        // has one) is a step too, and the bar ends before it, so the next rows only have to differ from the bar, not to be steady.
        for (int j = firstRow; j + 3 < px.rows; ++j)
            if (TitleBarDelta(TitleBarPixel(px, c, j), TitleBarPixel(px, c, j + 1)) > StepDelta
                && TitleBarDelta(TitleBarPixel(px, c, refRow), TitleBarPixel(px, c, j + 1)) > StepDelta
                && TitleBarDelta(TitleBarPixel(px, c, refRow), TitleBarPixel(px, c, j + 2)) > StepDelta
                && TitleBarDelta(TitleBarPixel(px, c, refRow), TitleBarPixel(px, c, j + 3)) > StepDelta) { end = j + 1; break; }
        if (end < px.rows && end > barH) barH = end;   // a column that never saw the bar end tells us nothing
    }
    return ClampTitleBarHeight(barH ? barH : fallback, s, steam);
}
