//+------------------------------------------------------------------+
//| AIGES PoC-06 probe. READ-ONLY: ping, tick, bars. No trade calls.   |
//| NOT YET COMPILED OR RUN: needs MetaEditor and a terminal.          |
//| Terminal setting: Tools > Options > Expert Advisors > allow        |
//| 127.0.0.1. "Allow Algo Trading" is not needed.                     |
//+------------------------------------------------------------------+
#property strict
input int    InpPort   = 18765;
input int    InpPollMs = 1;   // MQL5 sockets are client-only, so the EA polls
int    g_sock = INVALID_HANDLE;
string g_buf  = "";

// Checked before every read too: the user can switch the terminal to another account.
bool DemoOnly()
  {
   return AccountInfoInteger(ACCOUNT_LOGIN) != 0 &&
          AccountInfoInteger(ACCOUNT_TRADE_MODE) == ACCOUNT_TRADE_MODE_DEMO;
  }

int OnInit()
  {
   if(!DemoOnly())
     {
      Print("refused: demo account only");
      return INIT_FAILED;
     }
   EventSetMillisecondTimer(InpPollMs);
   return INIT_SUCCEEDED;
  }

void OnDeinit(const int reason)
  {
   EventKillTimer();
   if(g_sock != INVALID_HANDLE)
      SocketClose(g_sock);
  }

void OnTimer()
  {
   if(g_sock == INVALID_HANDLE || !SocketIsConnected(g_sock))
     {
      if(g_sock != INVALID_HANDLE)
         SocketClose(g_sock);
      g_buf  = "";
      g_sock = SocketCreate();
      if(g_sock == INVALID_HANDLE)
         return;
      if(!SocketConnect(g_sock, "127.0.0.1", InpPort, 1000))
        {
         SocketClose(g_sock);
         g_sock = INVALID_HANDLE;
         return;
        }
     }
   uint n = SocketIsReadable(g_sock);
   if(n == 0)
      return;
   uchar raw[];
   int got = SocketRead(g_sock, raw, n, 100);
   if(got <= 0)
      return;
   g_buf += CharArrayToString(raw, 0, got, CP_UTF8);
   int nl;
   while((nl = StringFind(g_buf, "\n")) >= 0)
     {
      string line = StringSubstr(g_buf, 0, nl);
      g_buf = StringSubstr(g_buf, nl + 1);
      Reply(Answer(line));
     }
  }

void Reply(const string s)
  {
   uchar out[];
   int len = StringToCharArray(s + "\n", out, 0, WHOLE_ARRAY, CP_UTF8) - 1;  // drop NUL
   int off = 0;
   while(off < len)
     {
      uchar part[];
      ArrayCopy(part, out, 0, off, len - off);
      int sent = SocketSend(g_sock, part, len - off);
      if(sent <= 0)
        {
         SocketClose(g_sock);
         g_sock = INVALID_HANDLE;
         return;
        }
      off += sent;
     }
  }

// Reads one flat field from the harness's own compact JSON. Not a general parser.
string Field(const string js, const string key)
  {
   int p = StringFind(js, "\"" + key + "\":");
   if(p < 0)
      return "";
   p += StringLen(key) + 3;
   bool quoted = StringGetCharacter(js, p) == '"';
   if(quoted)
      p++;
   int e = p;
   while(e < StringLen(js))
     {
      ushort c = StringGetCharacter(js, e);
      if(quoted ? c == '"' : (c == ',' || c == '}'))
         break;
      e++;
     }
   return StringSubstr(js, p, e - p);
  }

string Fail(const string id, const string why)
  {
   return StringFormat("{\"id\":%s,\"ok\":false,\"error\":\"%s\"}", id == "" ? "null" : id, why);
  }

long Pts(const double price, const int d) { return (long)MathRound(price * MathPow(10, d)); }

string Answer(const string req)
  {
   string id = Field(req, "id"), op = Field(req, "op"), sym = Field(req, "symbol");
   if(op == "ping")
      return StringFormat("{\"id\":%s,\"ok\":true,\"data\":{}}", id);
   if(op != "tick" && op != "bars")
      return Fail(id, "operation not allowed");
   if(!DemoOnly())
      return Fail(id, "refused: demo account only");
   if(!SymbolSelect(sym, true))
      return Fail(id, "unknown symbol");
   int d = (int)SymbolInfoInteger(sym, SYMBOL_DIGITS);
   if(op == "tick")
     {
      MqlTick t;
      if(!SymbolInfoTick(sym, t))
         return Fail(id, "no tick");
      return StringFormat("{\"id\":%s,\"ok\":true,\"data\":{\"symbol\":\"%s\",\"bid\":%I64d,\"ask\":%I64d,\"digits\":%d,\"time_msc\":%I64d}}",
                          id, sym, Pts(t.bid, d), Pts(t.ask, d), d, t.time_msc);
     }
   int want = (int)StringToInteger(Field(req, "count"));
   MqlRates r[];
   int n = want > 0 ? CopyRates(sym, PERIOD_H1, 0, want, r) : -1;
   if(n <= 0)
      return Fail(id, "no bars");
   string s = StringFormat("{\"id\":%s,\"ok\":true,\"data\":[", id);
   for(int i = 0; i < n; i++)
      s += StringFormat("%s{\"time\":%I64d,\"open\":%I64d,\"high\":%I64d,\"low\":%I64d,\"close\":%I64d,\"tick_volume\":%I64d,\"spread\":%d}",
                        i ? "," : "", (long)r[i].time, Pts(r[i].open, d), Pts(r[i].high, d),
                        Pts(r[i].low, d), Pts(r[i].close, d), r[i].tick_volume, r[i].spread);
   return s + "]}";
  }
//+------------------------------------------------------------------+
