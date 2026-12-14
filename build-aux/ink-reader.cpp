// SPDX-License-Identifier: GPL-3.0-or-later
// Keep WinRT and its apartment separate from GTK. Only page-local pen points
// enter this process. Results are word boxes and recognition alternatives.
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.UI.Input.Inking.h>
#include <algorithm>
#include <iostream>
#include <string>
#include <vector>
#include <cmath>
using namespace winrt;
using namespace Windows::Foundation;
using namespace Windows::UI::Input::Inking;

int main() try {
    init_apartment(apartment_type::multi_threaded);
    InkRecognizerContainer engine;
    auto languages = engine.GetRecognizers();
    if (!languages.Size()) return 2;
    InkStrokeContainer page;
    InkStrokeBuilder builder;
    unsigned int count;
    while (std::cin >> count) {
        if (!count || count > 1000000) return 3;
        std::vector<Point> points(count);
        for (auto &p : points) {
            if (!(std::cin >> p.X >> p.Y) || !std::isfinite(p.X) || !std::isfinite(p.Y)) return 3;
        }
        if (points.size() == 1) points.push_back({points[0].X + 0.1f, points[0].Y});
        page.AddStroke(builder.CreateStroke(single_threaded_vector<Point>(std::move(points))));
    }
    if (!page.GetStrokes().Size()) return 0;
    auto words = engine.RecognizeAsync(page, InkRecognitionTarget::All).get();
    for (auto const& word : words) {
        auto box = word.BoundingRect();
        std::cout << box.X << '\t' << box.Y << '\t' << box.Width << '\t' << box.Height;
        int n = 0;
        for (auto const& candidate : word.GetTextCandidates()) {
            auto text = to_string(candidate);
            for (auto &c : text) if (c == '\n' || c == '\r' || c == '\t') c = ' ';
            std::cout << '\t' << text;
            if (++n == 3) break;
        }
        std::cout << '\n';
    }
    return 0;
} catch (...) { return 2; } // A PC may have no handwriting language installed.
