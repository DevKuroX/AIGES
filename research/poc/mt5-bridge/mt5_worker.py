"""PoC MT5 worker: newline JSON over stdin/stdout, READ-ONLY allowlist.

Attaches to an MT5 terminal that the user has already logged in. It never receives a login
or password and never prints the account number. One process holds one terminal.
"""
import json
import sys


class Stub:
    def tick(self, a):
        return {"symbol": a.get("symbol"), "bid": 110000, "ask": 110008, "digits": 5}

    def bars(self, a):
        n = int(a["count"])
        if not 1 <= n <= 50_000:
            raise ValueError("bad count")
        out = []
        for i in range(n):
            o = 110_000 + (i * 37) % 500
            out.append({"time": 1_700_000_000 + i * 3600, "open": o, "high": o + 40, "low": o - 35,
                        "close": o + 5, "tick_volume": 1000 + i % 300, "spread": 8})
        return out


class Terminal:
    def __init__(self):
        import MetaTrader5 as mt5  # Windows only

        self.m = mt5
        if not mt5.initialize(timeout=60_000):
            raise RuntimeError(f"initialize failed: {mt5.last_error()}")
        self._demo_only()

    def _demo_only(self):
        """Before every read: the user can switch the terminal to another account."""
        info = self.m.account_info()
        if info is None:
            raise RuntimeError("no account is logged in")
        if info.trade_mode != self.m.ACCOUNT_TRADE_MODE_DEMO:
            self.m.shutdown()
            raise RuntimeError("refused: this PoC only runs against a demo account")

    def _digits(self, s):
        self._demo_only()
        i = self.m.symbol_info(s)
        if i is None:
            raise ValueError(f"unknown symbol: {self.m.last_error()}")
        return i.digits

    def tick(self, a):
        d = self._digits(a["symbol"])
        t = self.m.symbol_info_tick(a["symbol"])
        if t is None:
            raise ValueError(f"no tick: {self.m.last_error()}")
        return {"symbol": a["symbol"], "bid": round(t.bid * 10**d), "ask": round(t.ask * 10**d),
                "digits": d, "time_msc": t.time_msc}

    def bars(self, a):
        d = self._digits(a["symbol"])
        r = self.m.copy_rates_from_pos(a["symbol"], self.m.TIMEFRAME_H1, 0, int(a["count"]))
        if r is None:
            raise ValueError(f"no bars: {self.m.last_error()}")
        p = 10**d
        return [{"time": int(b["time"]), "open": round(b["open"] * p), "high": round(b["high"] * p),
                 "low": round(b["low"] * p), "close": round(b["close"] * p),
                 "tick_volume": int(b["tick_volume"]), "spread": int(b["spread"])} for b in r]


def main():
    src = Stub() if "--stub" in sys.argv else Terminal()
    ops = {"ping": lambda a: {}, "tick": src.tick, "bars": src.bars}
    for line in sys.stdin:
        rid = None
        try:
            q = json.loads(line)
            rid = q.get("id")
            fn = ops.get(q.get("op"))
            if fn is None:
                raise ValueError("operation not allowed")
            out = {"id": rid, "ok": True, "data": fn(q.get("args") or {})}
        except Exception as e:  # reported to the engine, never swallowed
            out = {"id": rid, "ok": False, "error": f"{type(e).__name__}: {e}"}
        sys.stdout.write(json.dumps(out, separators=(",", ":")) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
