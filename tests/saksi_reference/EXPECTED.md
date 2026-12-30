# Expected result (dihasilkan `run.py`)

Jangan diedit manual. Jalankan ulang `python3 run.py`.

## Execution dan kualitas tick

| ID | Status | Fill | Exit | Alasan | Ambigu | Total PnL | R | R saat fill (diagnostik) | Catatan |
|---|---|---|---|---|---|---|---|---|---|
| E-01 | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation |
| E-02 | EXPIRED_UNFILLED | — | — | — | — | — | — | — |  |
| E-03 | OPEN_AT_END | 110050 | — | — | — | — | — | — | resting_crossed |
| E-04 | UNFILLED_NO_QUOTE_EVIDENCE | — | — | — | — | — | — | — |  |
| E-05 | FILLED_CLOSED | 110040 | 109798 | SL | — | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| E-06 | FILLED_CLOSED | 110040 | 109498 | SL | — | -54.90 | -2.1197 | -2.2048 | marketable_at_activation; stale_mark 109900 |
| E-07 | FILLED_CLOSED | 110040 | 110500 | TP | — | 45.30 | 1.7490 | 1.8193 | marketable_at_activation; stale_mark 110300 |
| E-08 | FILLED_CLOSED | 110040 | 109798 | SL | ya | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| E-09 | FILLED_CLOSED | 110040 | 110500 | TP | — | 45.30 | 1.7490 | 1.8193 | marketable_at_activation |
| E-10 | FILLED_CLOSED | 110040 | 110298 | EXIT_EVENT | — | 25.10 | 0.9691 | 1.0080 | marketable_at_activation; X1:executed |
| E-11 | FILLED_CLOSED | 110040 | 110298 | EXIT_EVENT | — | 25.10 | 0.9691 | 1.0080 | marketable_at_activation; X1:not_applicable_duplicate; X3:rejected_out_of_order; Y1:ignored_other_signal; X1:executed; X2:not_applicable_closed |
| E-12 | FILLED_CLOSED | 110040 | 109788 | SL | — | -25.90 | -1.0000 | -1.0402 | marketable_at_activation; X1:not_applicable_closed |
| E-13 | FILLED_CLOSED | 110040 | 110098 | TIMEOUT | — | 5.10 | 0.1969 | 0.2048 | marketable_at_activation |
| E-14 | FILLED_CLOSED | 110040 | 109798 | SL | — | -24.90 | -0.9614 | -1.0000 | marketable_at_activation; spread entry $2.50 |
| E-15 | FILLED_CLOSED | 110040 | 109798 | SL | — | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| E-16 | FILLED_CLOSED | 110040 | 110098 | EXIT_EVENT | — | 1.60 | 0.0618 | 0.0643 | marketable_at_activation; swap -3.50 (5 malam, observed); X16:executed |
| E-16b | FILLED_CLOSED | 110040 | 110098 | EXIT_EVENT | — | 5.10 | 0.1969 | 0.2048 | marketable_at_activation; swap 0.00 (5 malam, observed); X16:executed |
| E-17 | FILLED_CLOSED | 110040 | 110098 | EXIT_EVENT | — | 1.60 | 0.0618 | 0.0643 | marketable_at_activation; swap -3.50 (5 malam, estimated); X16:executed |
| E-18 | NOT_EXECUTABLE | — | — | — | — | — | — | — |  |
| E-19 | FILLED_CLOSED | 110040 | 109698 | SL | — | -34.90 | -1.3475 | -1.4016 | marketable_at_activation; stale_mark 109950 |
| E-20 | BLOCKED | — | — | — | — | — | — | — |  |
| E-21 | FILLED_CLOSED | 90030 | 90328 | EXIT_EVENT | — | 32.29 | 0.9424 | 1.0078 | marketable_at_activation; spread entry $0.56; konversi own_pair ask 0.90340; XC:executed |
| E-22 | OPEN_AT_END | 110041 | — | — | — | — | — | — | marketable_at_activation |
| E-23 | OPEN_AT_END | 109980 | — | — | — | — | — | — | marketable_at_activation; below_zone |
| Q-01 | INCOMPLETE | 110040 | — | — | — | — | — | — | marketable_at_activation; quality feed_gaps |
| Q-02 | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation; quality out_of_order |
| Q-03 | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation; quality duplicates |
| Q-04 | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation; quality invalid |
| Q-05 | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation; quality spread_spikes |
| Q-06 | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation; quality clock_skew |
| K-01L | OPEN_AT_END | 110041 | — | — | — | — | — | — | marketable_at_activation |
| K-01S | OPEN_AT_END | 109960 | — | — | — | — | — | — | marketable_at_activation |
| K-02L | OPEN_AT_END | 110041 | — | — | — | — | — | — | marketable_at_activation |
| K-02S | OPEN_AT_END | 109960 | — | — | — | — | — | — | marketable_at_activation |
| K-04a | NOT_CREATED_EXPIRED | — | — | — | — | — | — | — |  |
| K-04b | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation |
| K-04bS | OPEN_AT_END | 109960 | — | — | — | — | — | — | marketable_at_activation |
| K-04c | EXPIRED_UNFILLED | — | — | — | — | — | — | — |  |
| K-08a | NOT_CREATED_LOCKOUT | — | — | — | — | — | — | — |  |
| K-08b | NOT_CREATED_LOCKOUT | — | — | — | — | — | — | — |  |
| K-08c | NOT_CREATED_LOCKOUT | — | — | — | — | — | — | — |  |
| K-09a | OPEN_AT_END | 110050 | — | — | — | — | — | — | resting_crossed |
| K-09b | CANCELLED | — | — | — | — | — | — | — | cancel_t 2025-01-06T00:00:10.500Z |
| K-09c | CANCELLED | — | — | — | — | — | — | — | cancel_t 2025-01-06T00:00:10.500Z |
| K-09aS | OPEN_AT_END | 109950 | — | — | — | — | — | — | resting_crossed |
| K-09bS | CANCELLED | — | — | — | — | — | — | — | cancel_t 2025-01-06T00:00:10.500Z |
| K-09d | CANCELLED | — | — | — | — | — | — | — | cancel_t 2025-01-07T00:00:00.000Z |
| K-09e | EXPIRED_UNFILLED | — | — | — | — | — | — | — |  |
| K-09f | CANCELLED | — | — | — | — | — | — | — | cancel_t 2025-01-06T00:00:10.500Z |
| K-10L | FILLED_CLOSED | 110040 | 109798 | SL | — | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| K-10S | FILLED_CLOSED | 109960 | 110202 | SL | — | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| K-11 | NOT_CREATED_LOCKOUT | — | — | — | — | — | — | — |  |
| K-12 | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation |
| K-13a | CANCEL_UNCONFIRMED | — | — | — | — | — | — | — |  |
| K-13b | FILLED_CLOSED | 110050 | 109798 | SL | — | -25.90 | -1.0000 | -1.0000 | resting_crossed |
| K-13bS | FILLED_CLOSED | 109950 | 110202 | SL | — | -25.90 | -1.0000 | -1.0000 | resting_crossed |
| K-19L | FILLED_CLOSED | 110040 | 110098 | EXIT_EVENT | — | 5.10 | 0.1969 | 0.2048 | marketable_at_activation; X19L:executed |
| K-19S | FILLED_CLOSED | 109960 | 109902 | EXIT_EVENT | — | 5.10 | 0.1969 | 0.2048 | marketable_at_activation; X19S:executed |
| K-S01 | FILLED_CLOSED | 109960 | 110202 | SL | — | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| K-S02 | FILLED_CLOSED | 109960 | 109500 | TP | — | 45.30 | 1.7490 | 1.8193 | marketable_at_activation |
| K-S03 | FILLED_CLOSED | 109960 | 110502 | SL | — | -54.90 | -2.1197 | -2.2048 | marketable_at_activation; stale_mark 110100 |
| K-S04 | FILLED_CLOSED | 109960 | 109500 | TP | — | 45.30 | 1.7490 | 1.8193 | marketable_at_activation; stale_mark 109700 |
| K-S05 | FILLED_CLOSED | 109960 | 110202 | SL | ya | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| K-S06 | FILLED_CLOSED | 109960 | 110252 | SL | — | -29.90 | -1.1544 | -1.2008 | marketable_at_activation |
| K-O13a | FILLED_CLOSED | 110040 | 109798 | SL | — | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| K-O13b | FILLED_CLOSED | 110040 | 109798 | SL | ya | -24.90 | -0.9614 | -1.0000 | marketable_at_activation; XO13:not_applicable_closed |
| K-SP01 | FILLED_CLOSED | 110050 | 109798 | SL | — | -25.90 | -1.0000 | -1.0000 | resting_crossed; spread entry $1.50 |
| K-40L | FILLED_CLOSED | 110010 | 109898 | SL | — | -11.90 | -3.0513 | — | marketable_at_activation |
| K-40S | FILLED_CLOSED | 109990 | 110102 | SL | — | -11.90 | -3.0513 | — | marketable_at_activation |
| K-41L | INCOMPLETE | 90030 | 89738 | SL | — | — | — | — | marketable_at_activation |
| K-41S | INCOMPLETE | 89970 | 90262 | SL | — | — | — | — | marketable_at_activation |
| K-41bL | FILLED_CLOSED | 90030 | 89738 | SL | — | -33.24 | -0.8645 | -0.9246 | marketable_at_activation; konversi own_pair bid 0.89740 |
| K-41bS | FILLED_CLOSED | 89970 | 90262 | SL | — | -33.05 | -0.8597 | -0.9195 | marketable_at_activation; konversi own_pair bid 0.90250 |
| K-42L | FILLED_CLOSED | 110040 | 110040 | TIMEOUT | — | 0.00 | 0.0000 | 0.0000 | marketable_at_activation; swap 0.00 (21 malam, observed) |
| K-42S | FILLED_CLOSED | 109960 | 109960 | TIMEOUT | — | 0.00 | 0.0000 | 0.0000 | marketable_at_activation; swap 0.00 (21 malam, observed) |
| K-42bL | FILLED_CLOSED | 110050 | 109798 | SL | — | -25.90 | -1.0000 | -1.0000 | resting_crossed |
| K-42bS | FILLED_CLOSED | 109950 | 110202 | SL | — | -25.90 | -1.0000 | -1.0000 | resting_crossed |
| K-43L | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation; stale_mark 109960 |
| K-43S | OPEN_AT_END | 109960 | — | — | — | — | — | — | marketable_at_activation; stale_mark 110040 |
| K-43bL | OPEN_AT_END | 110040 | — | — | — | — | — | — | marketable_at_activation |
| K-43bS | OPEN_AT_END | 109960 | — | — | — | — | — | — | marketable_at_activation |
| K-44L | FILLED_CLOSED | 110040 | 109798 | SL | ya | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| K-44S | FILLED_CLOSED | 109960 | 110202 | SL | ya | -24.90 | -0.9614 | -1.0000 | marketable_at_activation |
| K-44bL | INCOMPLETE | 110040 | — | — | — | — | — | — | marketable_at_activation |
| K-44bS | INCOMPLETE | 109960 | — | — | — | — | — | — | marketable_at_activation |
| K-45L | INCOMPLETE | 110040 | — | — | — | — | — | — | marketable_at_activation; X45L:pending |
| K-45S | INCOMPLETE | 109960 | — | — | — | — | — | — | marketable_at_activation |
| K-45bL | INCOMPLETE | 110040 | — | — | — | — | — | — | marketable_at_activation; X45bL:pending |
| K-45bS | INCOMPLETE | 109960 | — | — | — | — | — | — | marketable_at_activation |
| K-46L | EXPIRED_UNFILLED | — | — | — | — | — | — | — | X46L:not_applicable_no_position |
| K-46S | OPEN_AT_END | 109960 | — | — | — | — | — | — | marketable_at_activation; X46S:pending |

## Portfolio

```json
{
  "P-01": {
    "events": [
      {
        "t": "2025-01-06T12:00:00.000Z",
        "event": "SOFT_STOP",
        "loss": "300"
      },
      {
        "t": "2025-01-06T14:00:00.000Z",
        "event": "HARD_STOP",
        "loss": "510"
      }
    ],
    "final_state": "HARD_STOP"
  },
  "P-02": {
    "events": [],
    "final_state": "NORMAL",
    "boundaries_utc_in_window": [
      "2025-03-09T21:00:00.000Z",
      "2025-03-10T21:00:00.000Z"
    ]
  },
  "P-03": {
    "planned_new=200": {
      "current_loss": "200",
      "remaining_capacity": "300",
      "forward_plus_planned": "350",
      "decision": "REJECT"
    },
    "planned_new=140": {
      "current_loss": "200",
      "remaining_capacity": "300",
      "forward_plus_planned": "290",
      "decision": "ALLOW"
    }
  },
  "P-04": {
    "forward_exposure": "305.50",
    "from_entry_would_be": "500"
  },
  "P-05": {
    "lots": "0.09",
    "decision": "REDUCE",
    "margin": "55.00000",
    "margin_pct_of_equity": "5.50000",
    "margin_cap_passes": true,
    "effective_leverage_requested": "110.00000"
  },
  "P-06": {
    "lots": "0.27",
    "decision": "REDUCE",
    "margin_requested": "1100.00000"
  },
  "P-07": {
    "lots": "0.63",
    "decision": "REDUCE",
    "used_before": "237000.00000",
    "added_per_lot": "100000",
    "total_if_full": "337000.00000"
  },
  "P-08": {
    "status": "BEHAVIOURAL",
    "expected": "HALT persists across engine restart until manual activation",
    "note": "no numeric output; verified against storage in the SAKSI test"
  },
  "P-09": {
    "per_lot_planned_risk": "259.00",
    "A": {
      "lots": "0",
      "decision": "REJECT",
      "reason": "below minimum lot"
    },
    "B": {
      "lots": "0.38",
      "decision": "ALLOW"
    }
  },
  "P-10": {
    "signal_quality": {
      "n": 5,
      "total_pnl": "-34.30"
    },
    "portfolio_constrained": {
      "n": 3,
      "total_pnl": "-24.70"
    },
    "counterfactual_rejected": {
      "n": 2,
      "total_pnl": "-9.60"
    }
  },
  "P-11": {
    "suite_version": "1.1-proposed",
    "P-11a planned binding": {
      "planned_per_lot": "259.00",
      "stressed_per_lot": "259.00",
      "gap_points": 0,
      "profile_version": "syn-1",
      "limits": {
        "planned": "0.38",
        "stressed": "0.77"
      },
      "binding": "planned",
      "decision": "ALLOW",
      "lots": "0.38"
    },
    "P-11b stressed binding": {
      "planned_per_lot": "259.00",
      "stressed_per_lot": "559.00",
      "gap_points": 300,
      "profile_version": "syn-1",
      "limits": {
        "planned": "0.38",
        "stressed": "0.35"
      },
      "binding": "stressed",
      "decision": "ALLOW",
      "lots": "0.35"
    },
    "P-11b' stressed binding short": {
      "planned_per_lot": "259.00",
      "stressed_per_lot": "559.00",
      "gap_points": 300,
      "profile_version": "syn-1",
      "limits": {
        "planned": "0.38",
        "stressed": "0.35"
      },
      "binding": "stressed",
      "decision": "ALLOW",
      "lots": "0.35"
    },
    "P-11c below minimum": {
      "planned_per_lot": "259.00",
      "stressed_per_lot": "20259.00",
      "gap_points": 20000,
      "profile_version": "syn-1",
      "limits": {
        "planned": "0.38",
        "stressed": "0.00"
      },
      "binding": "stressed",
      "decision": "REJECT",
      "lots": "0",
      "reason": "below minimum lot"
    },
    "P-11d aggregate binding": {
      "current_loss": "0",
      "open_stressed_forward": "364.9500",
      "remaining_stress_budget": "135.0500",
      "planned_per_lot": "259.00",
      "stressed_per_lot": "559.00",
      "gap_points": 300,
      "profile_version": "syn-1",
      "limits": {
        "planned": "0.38",
        "stressed": "0.35",
        "aggregate": "0.24"
      },
      "binding": "aggregate",
      "decision": "ALLOW",
      "lots": "0.24"
    },
    "P-11d' aggregate with floating loss": {
      "current_loss": "90",
      "open_stressed_forward": "364.9500",
      "remaining_stress_budget": "45.0500",
      "planned_per_lot": "259.00",
      "stressed_per_lot": "559.00",
      "gap_points": 300,
      "profile_version": "syn-1",
      "limits": {
        "planned": "0.38",
        "stressed": "0.35",
        "aggregate": "0.08"
      },
      "binding": "aggregate",
      "decision": "ALLOW",
      "lots": "0.08"
    },
    "P-11e new profile expired": {
      "decision": "REJECT",
      "lots": "0",
      "reason": "stress profile unavailable for SYN.E"
    },
    "P-11f open position profile missing": {
      "decision": "HALT",
      "lots": "0",
      "reason": "stress profile unavailable for open position D"
    }
  },
  "P-12": {
    "order": [
      "SIG-A",
      "SIG-B"
    ]
  }
}
```

## Market

```json
{
  "M-02": {
    "expected_pnl_per_trade": "-2.1000",
    "reference_self_check": {
      "trades": 2000,
      "mean": "-2.2000",
      "se": "0.0770",
      "within_3se": true
    }
  },
  "M-05": {
    "theoretical_power_simple_test": 0.8038,
    "d": 0.05,
    "n": 2500,
    "alpha": 0.05,
    "rule": "statistics module power must not materially exceed this; lower is expected"
  },
  "M-06": {
    "bars": 401,
    "reversal_bar_indices": [
      239
    ],
    "regime_change_at_bar": 200
  },
  "M-03": {
    "max_pass_rate_accepted": 0.0707,
    "seeds": 1000,
    "alpha": 0.05
  },
  "M-01": {
    "expected_pnl_per_trade": "0",
    "condition": "zero spread, zero cost, bounded holding (optional stopping)"
  },
  "M-09": {
    "expected_pnl_per_trade": "= -(cost per trade) as M-02",
    "statistics": "FAIL or INCONCLUSIVE; PASS rate <= M-03 bound"
  },
  "M-10": {
    "expected_pnl_per_trade": "= -(cost per trade) as M-02",
    "use": "null distribution for SP-03"
  },
  "M-04": {
    "status": "COMPARE_WITH_SAKSI",
    "note": "reference trade list is produced when SAKSI runs the same series"
  },
  "M-07": {
    "status": "COMPARE_WITH_SAKSI",
    "note": "reference trade list is produced when SAKSI runs the same series"
  },
  "M-08": {
    "status": "COMPARE_WITH_SAKSI",
    "note": "reference trade list is produced when SAKSI runs the same series"
  }
}
```
