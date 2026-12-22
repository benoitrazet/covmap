# /// script
# requires-python = ">=3.11"
# dependencies = ["matplotlib>=3.8", "numpy", "plotly>=6"]
# ///
"""Check the benchmark figures offline with uv run skill_playground/test_plot.py."""

import unittest
from operator import attrgetter

import numpy as np

from plot import COLORS, Point, chart, frontier, gains, read_points, surface


size = attrgetter("size")


class FrontierTests(unittest.TestCase):
    def test_dominance_depends_on_displayed_costs_and_preserves_ties(self):
        a = Point("a", 10, "Bare", 5, 10, 200)
        b = Point("b", 10, "Skill", 5, 10, 200)
        c = Point("c", 12, "Bare", 4, 10, 100)
        d = Point("d", 12, "Bare", 4, 10, 200)
        self.assertEqual(frontier([a, b, c, d], size), [a, b, c])
        self.assertEqual(frontier([a, b, c, d], size, include_tokens=False), [a, b])

    def test_degenerate_fronts_have_no_surface(self):
        points = [Point(str(i), i, "Bare", i, 10, i * 100) for i in range(1, 4)]
        for group in [points[:2], points, [points[0], *points[:2]]]:
            self.assertIsNone(surface(group, group, size, "Bare", COLORS["Bare"]))

    def test_smooth_guides_preserve_exact_diamonds_and_increase_with_budget(self):
        data = [p for p in read_points() if p.size is not None]
        for combined in (False, True):
            fig = chart(data, size, "Total parameters (B)", combined=combined)
            guides = {t.name: t for t in fig.data if t.type == "surface"}
            self.assertEqual(set(guides), {"Global"} if combined else set(COLORS))
            for name, guide in guides.items():
                group = [p for p in data if combined or p.condition == name]
                dots = next(t for t in fig.data if t.name == name and t.meta == "points")
                diamonds = {(x, y, z) for x, y, z, symbol in zip(dots.x, dots.y, dots.z, dots.marker.symbol)
                            if symbol == "diamond"}
                best = frontier(group, size)
                self.assertEqual(diamonds, {(p.size, p.usage, p.rate) for p in best})

                x, y = np.meshgrid(guide.x, guide.y)
                z = np.asarray(guide.z)
                feasible = np.logical_or.reduce([(x >= p.size) & (y >= p.usage) for p in group])
                np.testing.assert_array_equal(np.isfinite(z), feasible)
                self.assertGreaterEqual(np.nanmin(z), min(p.rate for p in best) - .001)
                self.assertLessEqual(np.nanmax(z), max(p.rate for p in best) + .001)
                for dim in (0, 1):
                    self.assertGreaterEqual(np.nanmin(np.diff(z, axis=dim)), 0)

    def test_gains_use_measured_pairs_only(self):
        points = list(read_points())
        tutorial, skill = gains(points).data
        self.assertNotIn("GPT-6 Luna", tutorial.y)
        self.assertAlmostEqual(skill.x[skill.y.index("GPT-6 Luna")], 100 * 4 / 70)
        self.assertEqual(len(tutorial.y), sum(p.condition == "Tutorial" for p in points))


if __name__ == "__main__":
    unittest.main()
