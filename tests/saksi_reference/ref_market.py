"""Synthetic market generators, EWMAC reference, and analytic expectations (M-01..M-10).

Determinism: a self-contained SplitMix64 generator (no dependency on Python's
`random`), so any implementation can regenerate the same series from the seed.
EWMAC uses Decimal with a fixed precision context, so results are exact and
reproducible.
"""

from __future__ import annotations

from decimal import Decimal, localcontext
from statistics import NormalDist

from ref_core import D, Undecided

MASK = (1 << 64) - 1


class SplitMix64:
    def __init__(self, seed: int):
        self.state = seed & MASK

    def next(self) -> int:
        self.state = (self.state + 0x9E3779B97F4A7C15) & MASK
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        return z ^ (z >> 31)

    def coin(self) -> int:
        """+1 or -1 with equal probability (top bit)."""
        return 1 if (self.next() >> 63) else -1


def random_walk_mid(seed: int, start: int, n: int, step: int) -> list[int]:
    """Integer martingale: mid moves +-step points per tick."""
    g = SplitMix64(seed)
    out = [start]
    for _ in range(n - 1):
        out.append(out[-1] + step * g.coin())
    return out


def regime_series(seed: int, start: int, regimes: list[tuple[int, int]], noise_step: int) -> list[int]:
    """Daily closes: for each (days, drift_points_per_day), close += drift + noise_step * coin."""
    g = SplitMix64(seed)
    out = [start]
    for days, drift in regimes:
        for _ in range(days):
            out.append(out[-1] + drift + noise_step * g.coin())
    return out


# -------------------------------------------------------------------- EWMAC

def ewma(values: list[int], span: int) -> list[Decimal]:
    with localcontext() as ctx:
        ctx.prec = 50
        a = D(2) / D(span + 1)
        out = [D(values[0])]
        for v in values[1:]:
            out.append(a * D(v) + (1 - a) * out[-1])
        return out


def ewmac_direction(closes: list[int], fast: int = 16, slow: int = 64) -> list[int]:
    """+1 long, -1 short, 0 flat per close.

    O-10 (owner, 18 Dec 2026): an exactly zero forecast keeps the previous
    direction; with no previous position it stays flat (no entry)."""
    f, s = ewma(closes, fast), ewma(closes, slow)
    out = []
    for i, (x, y) in enumerate(zip(f, s)):
        d = x - y
        if i == 0:
            out.append(0)  # no history: no position
            continue
        out.append(out[-1] if d == 0 else (1 if d > 0 else -1))
    return out


def reversal_indices(direction: list[int]) -> list[int]:
    """Indices (bar closes) where the direction changes sign; the exit event and the
    new opposite entry are issued at that close."""
    return [i for i in range(1, len(direction))
            if direction[i - 1] != 0 and direction[i] != 0 and direction[i] != direction[i - 1]]


# --------------------------------------------------------- analytic results

def expected_cost_per_round_trip(spread_pts: int, slip_pts: int, lots: Decimal, vpp: Decimal,
                                 comm_side: Decimal) -> Decimal:
    """M-02: market entry at ask+slip, market exit at bid-slip, martingale mid."""
    return -(D(spread_pts + 2 * slip_pts) * lots * vpp) - 2 * comm_side * lots


def one_sided_power(d: float, n: int, alpha: float) -> float:
    """M-05: power of a one-sided z/t test with effect size d per observation."""
    z = NormalDist().inv_cdf(1 - alpha)
    return NormalDist().cdf(d * n ** 0.5 - z)


def binomial_band(n: int, p: float, k_sigma: float = 3.0) -> tuple[float, float]:
    """Acceptance band for an observed rate over n independent seeds."""
    sd = (p * (1 - p) / n) ** 0.5
    return max(0.0, p - k_sigma * sd), min(1.0, p + k_sigma * sd)
