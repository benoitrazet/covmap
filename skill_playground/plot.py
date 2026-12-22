# /// script
# requires-python = ">=3.11"
# dependencies = ["matplotlib>=3.8", "numpy", "plotly>=6"]
# ///
"""Render the benchmark from its aggregates without Inspect logs."""

import base64
import csv
from collections import defaultdict
from dataclasses import dataclass
from math import ceil
from pathlib import Path
from string import Template

import numpy as np
from matplotlib.figure import Figure
from matplotlib.patches import Rectangle
import plotly.graph_objects as go
from plotly.io import to_json
from plotly.offline import get_plotlyjs

ROOT = Path(__file__).resolve().parent
# Sources for parameters_b in results.csv (model card totals, in billions)
# https://ai.google.dev/gemma/docs/core/model_card_4
# https://huggingface.co/openai/gpt-oss-120b
# https://huggingface.co/Qwen/Qwen3-Coder-Next
# https://huggingface.co/Qwen/Qwen3-Next-80B-A3B-Instruct
# https://huggingface.co/Qwen/Qwen3-32B
# https://huggingface.co/nvidia/NVIDIA-Nemotron-3-Nano-30B-A3B-BF16
# https://huggingface.co/nvidia/NVIDIA-Nemotron-3-Super-120B-A12B-BF16
# https://aws.amazon.com/blogs/machine-learning/run-minimax-models-on-amazon-bedrock/
INK, MUTED = "#142C44", "#50667A"
COLORS = {"Bare": "#58677A", "Tutorial": "#2259CF", "Skill": "#008358"}


@dataclass(frozen=True)
class Point:
    model: str
    size: float | None
    condition: str
    passes: int
    attempts: int
    tokens: int

    @property
    def rate(self):
        return 100 * self.passes / self.attempts

    @property
    def usage(self):
        return self.tokens / self.attempts / 1000


def read_points():
    with (ROOT / "results.csv").open(encoding="utf-8", newline="") as file:
        for row in csv.DictReader(file):
            size = float(row["parameters_b"]) if row["parameters_b"] else None
            yield Point(row["model"], size, row["condition"].title(), int(row["passes"]),
                        int(row["attempts"]), int(row["tokens"]))


def by_model(points):
    rows = defaultdict(dict)
    for point in points:
        row = rows[point.model]
        if point.condition not in COLORS or point.condition in row:
            raise ValueError(f"Unknown or duplicate condition for {point.model} · {point.condition}")
        row[point.condition] = point
    return rows


def overview(points, path):
    rows = by_model(points)
    fig = Figure(figsize=(11.3, 3.45 + .44 * len(rows)))
    ax = fig.subplots()
    ax.set_position([.03, 0, .94, 1])
    ax.set(xlim=(0, 10.3), ylim=(len(rows) + 6.8, -1))
    ax.axis("off")

    def label(x, y, text, size=11, color=INK, bold=False, align="left"):
        ax.text(x, y, text, fontsize=size, color=color, va="center", ha=align,
                weight="bold" if bold else "normal")

    label(0, -.15, "COVMAP    /    DOCUMENTATION BENCHMARK", 10, MUTED, True)
    label(0, .87, "How much does documentation help?", 23, bold=True)
    label(0, 1.83, f"{len(rows)} models   ·   14 tasks   ·   5 attempts per task and condition   ·   "
                    f"{sum(p.attempts for p in points):,} scored attempts", 12, MUTED)
    label(0, 3.48, "Model", bold=True)
    label(2.64, 3.48, "Size", bold=True, align="right")
    ordered = sorted(rows.items(), key=lambda item: ("Tutorial" not in item[1], -item[1]["Skill"].rate))
    for i, (name, row) in enumerate(ordered):
        y = 4.46 + i
        size = row["Bare"].size
        label(0, y, name, bold=True)
        label(2.64, y, f"{size:g}B" if size else "—", color=MUTED, align="right")
        ax.axhline(y + .5, color="#E5EBF0", lw=.8)

    metrics = [("Success rate", "rate", "%", 100),
               ("Tokens / attempt", "usage", "k", max(p.usage for p in points))]
    for j, (title, field, suffix, maximum) in enumerate(metrics):
        start = 3.48 + j * 3.77
        label(start + 1.13, 2.7, title, 12, bold=True, align="center")
        for k, (condition, color) in enumerate(COLORS.items()):
            x = start + k * 1.13
            label(x, 3.48, condition, 10, color, True, "center")
            for i, (_, row) in enumerate(ordered):
                y = 4.46 + i
                if condition not in row:
                    label(x, y, "—", color=MUTED, align="center")
                    continue
                value = getattr(row[condition], field)
                ax.add_patch(Rectangle((x - .51, y - .35), 1.02 * value / maximum, .7,
                                       facecolor=color, alpha=.17, lw=0))
                label(x, y, f"{value:.1f}{suffix}", align="center")
    label(0, len(rows) + 4.85, "Dashes mark unmeasured conditions or unknown size. Size counts total parameters.", 10, MUTED)
    label(0, len(rows) + 5.67, "Token averages include cached input and failed attempts. Bars share a scale within each metric.", 10, MUTED)
    fig.savefig(path, dpi=160)


def frontier(points, axis, *, include_tokens=True):
    """Maximize success and minimize the costs displayed in this view."""
    def dominates(q, p):
        costs = [(axis(q), axis(p)), (-q.rate, -p.rate)]
        if include_tokens:
            costs.append((q.usage, p.usage))
        return all(a <= b for a, b in costs) and any(a < b for a, b in costs)

    return [p for p in points if not any(dominates(q, p) for q in points)]


def surface(group, best, axis, name, color):
    """Smooth the best success attainable within each pair of budget limits."""
    xy = np.array([(axis(p), p.usage) for p in best])
    if len(best) < 3 or np.linalg.matrix_rank(xy - xy[0]) < 2:
        return None

    # Use the full observed budget range, evenly spaced on the displayed axes.
    n = 81
    x = np.geomspace(min(axis(p) for p in group), max(axis(p) for p in group), n)
    y = np.linspace(min(p.usage for p in group), max(p.usage for p in group), n)
    rates = np.full((n, n), np.nan)
    for p in best:
        fits = (x >= axis(p)) & (y[:, None] >= p.usage)
        rates[fits] = np.fmax(rates[fits], p.rate)

    # A separable Gaussian blur preserves the increasing budget envelope.
    # Extend the lowest rate at the edges, then hide infeasible budgets.
    i = np.linspace(0, 1, n)
    weights = np.exp(-.5 * ((i - i[:, None]) / .085) ** 2)
    weights /= weights.sum(axis=1, keepdims=True)
    z = weights @ np.nan_to_num(rates, nan=np.nanmin(rates)) @ weights.T
    z[np.isnan(rates)] = np.nan
    return go.Surface(name=name, x=x.tolist(), y=y.tolist(), z=z.round(3).tolist(),
                      colorscale=[[0, "#ddeafa"], [1, color]], showscale=False,
                      opacity=.56, hoverinfo="skip", meta="guide",
                      contours=dict(z=dict(show=True, start=10, end=90, size=10, color=color, width=1)),
                      lighting=dict(ambient=.86, diffuse=.55, specular=.05))


def tooltip(p, bare):
    size = f"{p.size:g}B" if p.size else "Unknown size"
    text = (f"<b>{p.model} · {p.condition}</b><br>{p.passes}/{p.attempts} passed · {p.rate:.1f}%"
            f"<br>{p.usage:.1f}k tokens per attempt · {size}")
    if p.condition != "Bare":
        text += (f"<br>vs Bare &nbsp; {p.rate - bare.rate:+.1f} pp · "
                 f"{p.usage - bare.usage:+.1f}k tokens ({p.usage / bare.usage:.2f}×)")
    return text


def chart(points, axis, title, *, spatial=True, combined=False):
    rows = by_model(points)
    fig = go.Figure()
    scatter = go.Scatter3d if spatial else go.Scatter

    def coords(series):
        data = dict(x=[axis(p) if p else None for p in series])
        if spatial:
            data.update(y=[p.usage if p else None for p in series],
                        z=[p.rate if p else None for p in series])
        else:
            data.update(y=[p.rate if p else None for p in series])
        return data

    groups = {"Global": points} if combined else {
        name: [p for p in points if p.condition == name] for name in COLORS
    }
    fronts = {name: frontier(group, axis, include_tokens=spatial) for name, group in groups.items()}
    for name, best in fronts.items():
        color = COLORS.get(name, "#7146AC")
        if spatial:
            guide = surface(groups[name], best, axis, name, color)
            if guide is not None:
                fig.add_trace(guide)
        elif len(best) > 1:
            fig.add_trace(scatter(**coords(sorted(best, key=axis)), mode="lines",
                                  line=dict(color=color, width=2, dash="dot"),
                                  name=name, meta="guide", hoverinfo="skip"))

    # Each link is a within-model comparison to the same baseline.
    for name in ("Tutorial", "Skill"):
        links = [p for row in rows.values() if name in row for p in (row["Bare"], row[name], None)]
        fig.add_trace(scatter(**coords(links), name=name, meta="link", mode="lines",
                              hoverinfo="skip", line=dict(color=COLORS[name], width=1.5), opacity=.44))

    diamond, circle = (11, 7) if spatial else (14, 10)
    for name, subset in groups.items():
        best = fronts[name]
        fig.add_trace(scatter(
            **coords(subset), name=name, meta="points", mode="markers",
            text=[p.model for p in subset],
            marker=dict(color=[COLORS[p.condition] for p in subset],
                        size=[diamond if p in best else circle for p in subset],
                        line=dict(color="white", width=1),
                        symbol=["diamond" if p in best else "circle" for p in subset]),
            hovertext=[tooltip(p, rows[p.model]["Bare"]) +
                       ("<br>Pareto frontier" if p in best else "<br>Dominated") for p in subset],
            hovertemplate="%{hovertext}<extra></extra>"))

    costs = [axis(p) for p in points]
    success = dict(title="Success", range=[-3, 102], ticksuffix="%", dtick=20)
    if spatial:
        x = dict(title=title + " · log scale", type="log", tickvals=[5, 10, 20, 40, 80, 160, 320],
                 range=np.log10([min(costs) * .88, max(costs) * 1.12]).tolist())
        tokens = dict(title="Tokens / attempt (k)", dtick=40,
                      range=[0, max(p.usage for p in points) * 1.06])
        for a in (x, tokens, success):
            a.update(showbackground=True, backgroundcolor="#F5F8FB", gridcolor="#D7E1EA",
                     tickangle=0, tickfont_size=11, title_font_size=13)
        fig.update_layout(scene=dict(xaxis=x, yaxis=tokens, zaxis=success,
                          camera=dict(eye=dict(x=-1.72, y=-2.22, z=1.2), center=dict(z=-.05),
                                      projection=dict(type="orthographic")),
                          aspectmode="manual", aspectratio=dict(x=1.6, y=1.35, z=1.05)),
                          margin=dict(l=0, r=0, b=0, t=0))
    else:
        x = dict(title=title, range=[0, 10 * ceil(max(costs) * 1.06 / 10)])
        fig.update_layout(xaxis=x, yaxis=success, margin=dict(l=70, r=25, t=28, b=60))
    return fig


def gains(points):
    rows = sorted(by_model(points).values(), key=lambda row: row["Skill"].rate - row["Bare"].rate)
    fig = go.Figure()
    for name in ("Tutorial", "Skill"):
        measured = [row for row in rows if name in row]
        delta = [row[name].rate - row["Bare"].rate for row in measured]
        fig.add_bar(name=name, orientation="h", x=delta, y=[row[name].model for row in measured],
                    marker_color=COLORS[name], text=[f"{d:+.1f}" for d in delta], textposition="outside",
                    hovertext=[tooltip(row[name], row["Bare"]) for row in measured],
                    hovertemplate="%{hovertext}<extra></extra>")
    fig.update_layout(barmode="group", xaxis=dict(title="Success gain over Bare (percentage points)",
                      rangemode="tozero"),
                      yaxis=dict(automargin=True, categoryorder="array", categoryarray=[r["Bare"].model for r in rows]),
                      margin=dict(l=145, r=20, b=55, t=10))
    return fig


def interactive(points, png, html):
    sized = [p for p in points if p.size is not None]
    figures = {}
    for key, data, axis, title, spatial in [
        ("size", sized, lambda p: p.size, "Total parameters (B)", True),
        ("tokens", points, lambda p: p.usage, "Mean tokens per attempt (k)", False),
        ("parameters", sized, lambda p: p.size, "Total parameters (B)", False),
    ]:
        for combined in (False, True):
            figures[key + ("Global" if combined else "")] = chart(
                data, axis, title, spatial=spatial, combined=combined)
    figures["gains"] = gains(points)
    for key, fig in figures.items():
        fig.update_layout(template="none", showlegend=False, uirevision=key.removesuffix("Global"),
                          font=dict(color=INK, size=13, family="system-ui"),
                          hoverlabel=dict(bgcolor="white", font_color=INK))
    rows = by_model(points)
    matched = [row for row in rows.values() if COLORS.keys() <= row.keys()]
    summary = []
    for name, color in COLORS.items():
        passed = sum(row[name].passes for row in matched)
        attempts = sum(row[name].attempts for row in matched)
        usage = sum(row[name].tokens for row in matched) / attempts / 1000
        summary.append(f'<div style="color:{color}"><b>{name} &nbsp; {100*passed/attempts:.1f}%</b>'
                       f'<span>{passed}/{attempts} passed · {usage:.1f}k tokens per attempt</span></div>')
    page = Template((ROOT / "frontier.html.in").read_text())
    html.write_text(page.substitute(
        plotly=get_plotlyjs(), charts=to_json(figures, validate=False),
        image=base64.b64encode(png.read_bytes()).decode(), summary="".join(summary),
        models=len(rows), matched=len(matched), attempts=f"{sum(p.attempts for p in points):,}",
        **COLORS), encoding="utf-8")


if __name__ == "__main__":
    points = list(read_points())
    png = ROOT / "results.png"
    html = ROOT / "_runs" / "frontier.html"
    html.parent.mkdir(exist_ok=True)
    overview(points, png)
    interactive(points, png, html)
    print(png, html, sep="\n")
