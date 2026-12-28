# Scale table

Written by testbeds/bench/scale_table.py from the nightly (plan 0003, Step 24).

| Repository | .NET read as | Wall-clock | Peak memory | Modules | Measured in run |
| --- | --- | --- | --- | --- | --- |
| [n8n-io/n8n](https://github.com/n8n-io/n8n/tree/f89687fd8751970cdf8b9cb76761a1258728ca62) | - | 12.17 s | 2012 MB | javascript 1500, python 168, typescript 21244, unknown 4102 | [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634) |
| [grafana/grafana](https://github.com/grafana/grafana/tree/423f85091b0a63a21fb571122a933133da1652cd) | - | 0.79 s | 179 MB | javascript 52, typescript 2077, unknown 351 | [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634) |
| [elastic/kibana](https://github.com/elastic/kibana/tree/b502e688526bca862855361abf0081d84e65c547) | - | 10.68 s | 611 MB | javascript 271, typescript 6825, unknown 390 | [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634) |
| [dotnet/aspnetcore](https://github.com/dotnet/aspnetcore/tree/b4be275a3b4fd83c304e7377403561a73eb4249e) | compiled | 31.78 s | 5607 MB | dotnet 10141, javascript 264, typescript 207, unknown 69 | [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634) |
| [dotnet/aspnetcore](https://github.com/dotnet/aspnetcore/tree/b4be275a3b4fd83c304e7377403561a73eb4249e) | source | 9.7 s | 560 MB | dotnet 10141, javascript 264, typescript 207, unknown 69 | [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634) |
| [jellyfin/jellyfin](https://github.com/jellyfin/jellyfin/tree/fd75964da853765d63101b4889f23a4161e2758b) | compiled | 6.68 s | 971 MB | dotnet 2317 | [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634) |
| [home-assistant/core](https://github.com/home-assistant/core/tree/f50d777440e878554ef6872062341d24c6da0289) | - | 11.15 s | 2229 MB | javascript 3, python 22920, typescript 2, unknown 1 | [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634) |

Stop hook on dotnet/aspnetcore in source mode: p95 1.949 s over 200 edits on 4 CPUs, run [52286955634](https://github.com/benbahrenburg/rulebearing/actions/runs/52286955634).
