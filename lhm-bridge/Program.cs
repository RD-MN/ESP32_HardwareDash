using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using LibreHardwareMonitor.Hardware;

namespace LhmBridge;

internal sealed class BridgeResponse
{
    [JsonPropertyName("ok")]
    public bool Ok { get; set; } = true;

    [JsonPropertyName("err")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Err { get; set; }

    [JsonPropertyName("derived")]
    public DerivedMetrics Derived { get; set; } = new();

    [JsonPropertyName("values")]
    public Dictionary<string, double> Values { get; set; } = new();

    [JsonPropertyName("nics")]
    public List<NicSample> Nics { get; set; } = new();

    [JsonPropertyName("tree")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public List<HardwareNode>? Tree { get; set; }
}

internal sealed class DerivedMetrics
{
    [JsonPropertyName("cpu_percent")] public int CpuPercent { get; set; }
    [JsonPropertyName("cpu_temp")] public double CpuTemp { get; set; }
    [JsonPropertyName("cpu_watt")] public int CpuWatt { get; set; }
    [JsonPropertyName("gpu_percent")] public int GpuPercent { get; set; }
    [JsonPropertyName("gpu_temp")] public double GpuTemp { get; set; }
    [JsonPropertyName("gpu_watt")] public int GpuWatt { get; set; }
    [JsonPropertyName("fps")] public int Fps { get; set; }
    [JsonPropertyName("cpu_rpm")] public int CpuRpm { get; set; }
    [JsonPropertyName("case_rpm")] public int CaseRpm { get; set; }
    [JsonPropertyName("gpu_rpm")] public int GpuRpm { get; set; }
    [JsonPropertyName("gpu_clock")] public int GpuClock { get; set; }
    [JsonPropertyName("vram_used")] public int VramUsed { get; set; }
    [JsonPropertyName("ram_used")] public int RamUsed { get; set; }
}

internal sealed class NicSample
{
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("is_wifi")] public bool IsWifi { get; set; }
    [JsonPropertyName("down_bps")] public ulong DownBps { get; set; }
    [JsonPropertyName("up_bps")] public ulong UpBps { get; set; }
    [JsonPropertyName("util")] public double Util { get; set; }
}

internal sealed class HardwareNode
{
    [JsonPropertyName("hw")] public string Hw { get; set; } = "";
    [JsonPropertyName("hw_type")] public string HwType { get; set; } = "";
    [JsonPropertyName("sensors")] public List<SensorEntry> Sensors { get; set; } = new();
}

internal sealed class SensorEntry
{
    [JsonPropertyName("key")] public string Key { get; set; } = "";
    [JsonPropertyName("name")] public string Name { get; set; } = "";
    [JsonPropertyName("type")] public string Type { get; set; } = "";
    [JsonPropertyName("val")] public double Val { get; set; }
    [JsonPropertyName("unit")] public string Unit { get; set; } = "";
}

internal static class Program
{
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        WriteIndented = false
    };

    private static string NormalizeKey(params string[] parts)
    {
        return string.Join("_", parts)
            .ToLowerInvariant()
            .Replace(' ', '_')
            .Replace('-', '_');
    }

    private static string MakeUniqueKey(Dictionary<string, double> values, string baseKey, SensorType st)
    {
        if (!values.ContainsKey(baseKey)) return baseKey;
        string typed = $"{baseKey}_{st.ToString().ToLowerInvariant()}";
        if (!values.ContainsKey(typed)) return typed;
        int n = 2;
        while (values.ContainsKey($"{typed}_{n}"))
        {
            n++;
        }
        return $"{typed}_{n}";
    }

    private static string SensorUnit(SensorType st) => st switch
    {
        SensorType.Temperature => "°C",
        SensorType.Load => "%",
        SensorType.Power => "W",
        SensorType.Fan => "RPM",
        SensorType.Clock => "MHz",
        SensorType.Voltage => "V",
        SensorType.Current => "A",
        SensorType.Data => "GB",
        SensorType.SmallData => "MB",
        SensorType.Throughput => "B/s",
        SensorType.Factor => "",
        SensorType.Control => "%",
        SensorType.Level => "%",
        SensorType.Frequency => "Hz",
        _ => ""
    };

    private static BridgeResponse PollComputer(Computer computer, bool pollAllHw, bool includeTree, HashSet<string>? extraHwTypes)
    {
        var resp = new BridgeResponse();
        if (includeTree) resp.Tree = new List<HardwareNode>();

        double gpuLoadD3d = 0;
        double gpuLoadCore = 0;

        foreach (IHardware hw in computer.Hardware)
        {
            HardwareType hwType = hw.HardwareType;
            bool isCore = hwType == HardwareType.Cpu
                || hwType == HardwareType.GpuNvidia
                || hwType == HardwareType.GpuAmd
                || hwType == HardwareType.GpuIntel
                || hwType == HardwareType.Network;

            if (!pollAllHw && !isCore && (extraHwTypes == null || !extraHwTypes.Contains(hwType.ToString())))
            {
                continue;
            }

            try
            {
                hw.Update();
            }
            catch
            {
                continue;
            }

            HardwareNode? node = includeTree
                ? new HardwareNode { Hw = hw.Name, HwType = hwType.ToString() }
                : null;

            if (hwType == HardwareType.Network)
            {
                string nameLow = hw.Name.ToLowerInvariant();
                bool isWifi = nameLow.Contains("wi-fi") || nameLow.Contains("wireless") || nameLow.Contains("wlan");
                string prefix = isWifi ? "wi-fi" : "ethernet";
                ulong downBps = 0;
                ulong upBps = 0;
                double util = 0;

                foreach (ISensor s in hw.Sensors)
                {
                    if (!s.Value.HasValue || !double.IsFinite(s.Value.Value)) continue;
                    double val = s.Value.Value;
                    string sname = s.Name.ToLowerInvariant().Replace(' ', '_').Replace('-', '_');
                    string normKey;
                    if (sname.Contains("upload"))
                    {
                        normKey = $"{prefix}_upload_speed";
                        upBps = (ulong)Math.Clamp(val * 8.0, 0.0, 1e15);
                    }
                    else if (sname.Contains("download"))
                    {
                        normKey = $"{prefix}_download_speed";
                        downBps = (ulong)Math.Clamp(val * 8.0, 0.0, 1e15);
                    }
                    else if (sname.Contains("utilization"))
                    {
                        normKey = $"{prefix}_network_utilization";
                        util = val;
                    }
                    else
                    {
                        normKey = NormalizeKey(hw.Name, s.Name);
                    }

                    double rounded = Math.Round(val, 2);
                    resp.Values[normKey] = resp.Values.TryGetValue(normKey, out double prevVal)
                        ? Math.Max(prevVal, rounded)
                        : rounded;
                    string treeKey = MakeUniqueKey(resp.Values, NormalizeKey(hw.Name, s.Name), s.SensorType);
                    if (treeKey != normKey)
                    {
                        resp.Values[treeKey] = rounded;
                    }
                    node?.Sensors.Add(new SensorEntry
                    {
                        Key = treeKey,
                        Name = s.Name,
                        Type = s.SensorType.ToString(),
                        Val = rounded,
                        Unit = SensorUnit(s.SensorType)
                    });
                }

                resp.Nics.Add(new NicSample
                {
                    Name = hw.Name,
                    IsWifi = isWifi,
                    DownBps = downBps,
                    UpBps = upBps,
                    Util = Math.Round(util, 2)
                });
                if (node != null) resp.Tree!.Add(node);
                continue;
            }

            foreach (IHardware sub in hw.SubHardware)
            {
                try { sub.Update(); } catch { continue; }
                foreach (ISensor s in sub.Sensors)
                {
                    if (!s.Value.HasValue || !double.IsFinite(s.Value.Value)) continue;
                    double val = s.Value.Value;
                    string key = MakeUniqueKey(resp.Values, NormalizeKey(hw.Name, sub.Name, s.Name), s.SensorType);
                    resp.Values[key] = Math.Round(val, 2);
                    node?.Sensors.Add(new SensorEntry
                    {
                        Key = key,
                        Name = $"{sub.Name} / {s.Name}",
                        Type = s.SensorType.ToString(),
                        Val = Math.Round(val, 2),
                        Unit = SensorUnit(s.SensorType)
                    });

                    if (hwType == HardwareType.Motherboard && s.SensorType == SensorType.Fan)
                    {
                        string sl = s.Name.ToLowerInvariant();
                        int rpm = (int)Math.Round(val);
                        if (sl.Contains("fan #2") || sl.Contains("cpu"))
                            resp.Derived.CpuRpm = Math.Max(resp.Derived.CpuRpm, rpm);
                        if (sl.Contains("fan #3") || sl.Contains("sys") || sl.Contains("cha"))
                            resp.Derived.CaseRpm = Math.Max(resp.Derived.CaseRpm, rpm);
                    }
                }
            }

            foreach (ISensor s in hw.Sensors)
            {
                if (!s.Value.HasValue || !double.IsFinite(s.Value.Value)) continue;
                double val = s.Value.Value;
                string key = MakeUniqueKey(resp.Values, NormalizeKey(hw.Name, s.Name), s.SensorType);
                resp.Values[key] = Math.Round(val, 2);
                node?.Sensors.Add(new SensorEntry
                {
                    Key = key,
                    Name = s.Name,
                    Type = s.SensorType.ToString(),
                    Val = Math.Round(val, 2),
                    Unit = SensorUnit(s.SensorType)
                });

                string sl = s.Name.ToLowerInvariant();
                if (hwType == HardwareType.Cpu)
                {
                    if (s.SensorType == SensorType.Load && sl.Contains("total"))
                        resp.Derived.CpuPercent = (int)Math.Round(val);
                    else if (s.SensorType == SensorType.Temperature &&
                        (sl.Contains("tctl/tdie") || sl.Contains("core max") || sl.Contains("package") || sl.Contains("die") || sl.Contains("core")))
                        resp.Derived.CpuTemp = Math.Max(resp.Derived.CpuTemp, Math.Round(val, 1));
                    else if (s.SensorType == SensorType.Power &&
                        (sl.Contains("package") || sl.Contains("power") || sl.Contains("cpu")))
                        resp.Derived.CpuWatt = Math.Max(resp.Derived.CpuWatt, (int)Math.Round(val));
                }
                else if (hwType == HardwareType.GpuNvidia || hwType == HardwareType.GpuAmd || hwType == HardwareType.GpuIntel)
                {
                    if (s.SensorType == SensorType.Load)
                    {
                        if (sl.Contains("d3d 3d")) gpuLoadD3d = Math.Max(gpuLoadD3d, val);
                        else if (sl.Contains("core")) gpuLoadCore = Math.Max(gpuLoadCore, val);
                    }
                    else if (s.SensorType == SensorType.Temperature &&
                        (sl.Contains("hot spot") || sl.Contains("core") || sl.Contains("gpu")))
                        resp.Derived.GpuTemp = Math.Max(resp.Derived.GpuTemp, Math.Round(val, 1));
                    else if (s.SensorType == SensorType.Fan)
                        resp.Derived.GpuRpm = Math.Max(resp.Derived.GpuRpm, (int)Math.Round(val));
                    else if (s.SensorType == SensorType.Power)
                        resp.Derived.GpuWatt = Math.Max(resp.Derived.GpuWatt, (int)Math.Round(val));
                    else if (s.SensorType == SensorType.Clock && sl.Contains("core"))
                        resp.Derived.GpuClock = Math.Max(resp.Derived.GpuClock, (int)Math.Round(val));
                    else if (s.SensorType == SensorType.Factor && sl.Contains("fps"))
                        resp.Derived.Fps = Math.Max(resp.Derived.Fps, (int)Math.Round(val));
                    else if (s.SensorType == SensorType.SmallData && sl.Contains("memory used") && !sl.Contains("shared"))
                        resp.Derived.VramUsed = Math.Max(resp.Derived.VramUsed, (int)Math.Round(val));
                    else if (s.SensorType == SensorType.Data && sl.Contains("memory used") && !sl.Contains("shared"))
                    {
                        // SensorType.Data in LibreHardwareMonitor is always reported in GB
                        int vramMb = (int)Math.Clamp(Math.Round(val * 1024.0), 0.0, int.MaxValue);
                        resp.Derived.VramUsed = Math.Max(resp.Derived.VramUsed, vramMb);
                    }
                }
                // Physical RAM is read via Win32 GlobalMemoryStatusEx in PopulateSystemMemory
                // to avoid LibreHardwareMonitorLib's RAMSPDToolkit hanging on Global\Access_SMBUS.HTP.Method.
            }

            if (node != null) resp.Tree!.Add(node);
        }

        PopulateSystemMemory(resp, includeTree);
        resp.Derived.GpuPercent = (int)Math.Round(Math.Max(gpuLoadD3d, gpuLoadCore));

        // Populate backwards-compatible derived aliases in Values
        resp.Values["cpu_percent"] = resp.Derived.CpuPercent;
        resp.Values["cpu_temp"] = resp.Derived.CpuTemp;
        resp.Values["cpu_watt"] = resp.Derived.CpuWatt;
        resp.Values["gpu_percent"] = resp.Derived.GpuPercent;
        resp.Values["gpu_temp"] = resp.Derived.GpuTemp;
        resp.Values["gpu_watt"] = resp.Derived.GpuWatt;
        resp.Values["fps"] = resp.Derived.Fps;
        resp.Values["cpu_rpm"] = resp.Derived.CpuRpm;
        resp.Values["case_rpm"] = resp.Derived.CaseRpm;
        resp.Values["gpu_rpm"] = resp.Derived.GpuRpm;
        resp.Values["gpu_clock"] = resp.Derived.GpuClock;
        resp.Values["vram_used"] = resp.Derived.VramUsed;
        resp.Values["ram_used"] = resp.Derived.RamUsed;

        return resp;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Auto)]
    private struct MEMORYSTATUSEX
    {
        public uint dwLength;
        public uint dwMemoryLoad;
        public ulong ullTotalPhys;
        public ulong ullAvailPhys;
        public ulong ullTotalPageFile;
        public ulong ullAvailPageFile;
        public ulong ullTotalVirtual;
        public ulong ullAvailVirtual;
        public ulong ullAvailExtendedVirtual;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Auto, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GlobalMemoryStatusEx(ref MEMORYSTATUSEX lpBuffer);

    /// <summary>
    /// Reads system physical memory stats via Win32 GlobalMemoryStatusEx so LHM does not
    /// touch SMBus SPD sensors guarded by Global\Access_SMBUS.HTP.Method.
    /// </summary>
    private static void PopulateSystemMemory(BridgeResponse resp, bool includeTree)
    {
        var mem = new MEMORYSTATUSEX { dwLength = (uint)Marshal.SizeOf<MEMORYSTATUSEX>() };
        if (!GlobalMemoryStatusEx(ref mem) || mem.ullTotalPhys == 0)
            return;

        ulong usedBytes = mem.ullTotalPhys >= mem.ullAvailPhys ? mem.ullTotalPhys - mem.ullAvailPhys : 0;
        const double bytesPerGb = 1024.0 * 1024.0 * 1024.0;
        const double bytesPerMb = 1024.0 * 1024.0;

        double usedGb = Math.Round(usedBytes / bytesPerGb, 2);
        double availGb = Math.Round(mem.ullAvailPhys / bytesPerGb, 2);
        double loadPct = Math.Round((double)usedBytes * 100.0 / mem.ullTotalPhys, 1);

        resp.Derived.RamUsed = (int)Math.Round(usedBytes / bytesPerMb);
        resp.Values["total_memory_memory_used"] = usedGb;
        resp.Values["total_memory_memory_available"] = availGb;
        resp.Values["total_memory_memory"] = loadPct;

        if (includeTree && resp.Tree != null)
        {
            resp.Tree.Add(new HardwareNode
            {
                Hw = "Total Memory",
                HwType = "Memory",
                Sensors = new List<SensorEntry>
                {
                    new() { Key = "total_memory_memory_used", Name = "Memory Used", Type = "Data", Val = usedGb, Unit = "GB" },
                    new() { Key = "total_memory_memory_available", Name = "Memory Available", Type = "Data", Val = availGb, Unit = "GB" },
                    new() { Key = "total_memory_memory", Name = "Memory", Type = "Load", Val = loadPct, Unit = "%" }
                }
            });
        }
    }

    public static int Main()
    {
        var computer = new Computer
        {
            IsCpuEnabled = true,
            IsGpuEnabled = true,
            // Disabled: LibreHardwareMonitorLib's RAMSPDToolkit probe can deadlock on Global\Access_SMBUS.HTP.Method.
            IsMemoryEnabled = false,
            IsMotherboardEnabled = true,
            IsControllerEnabled = true,
            IsNetworkEnabled = true,
            IsStorageEnabled = true
        };

        try
        {
            computer.Open();
        }
        catch (Exception ex)
        {
            Console.WriteLine(JsonSerializer.Serialize(new BridgeResponse { Ok = false, Err = ex.Message }, JsonOpts));
            Console.Out.Flush();
            return 1;
        }

        try
        {
            string? line;
            while ((line = Console.ReadLine()) != null)
            {
                line = line.Trim();
                if (line.Length == 0) continue;
                if (line.Equals("quit", StringComparison.OrdinalIgnoreCase)) break;

                bool includeTree = line.Equals("all", StringComparison.OrdinalIgnoreCase);
                bool pollAllHw = includeTree || line.Equals("values", StringComparison.OrdinalIgnoreCase);
                HashSet<string>? extra = null;
                if (!pollAllHw && line.StartsWith("fast", StringComparison.OrdinalIgnoreCase))
                {
                    extra = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                    int sp = line.IndexOf(' ');
                    if (sp > 0)
                    {
                        foreach (string part in line[(sp + 1)..].Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
                        {
                            extra.Add(part);
                        }
                    }
                }

                BridgeResponse resp;
                try
                {
                    resp = PollComputer(computer, pollAllHw, includeTree, extra);
                }
                catch (Exception ex)
                {
                    resp = new BridgeResponse { Ok = false, Err = ex.Message };
                }
                Console.WriteLine(JsonSerializer.Serialize(resp, JsonOpts));
                Console.Out.Flush();
            }
        }
        finally
        {
            try { computer.Close(); } catch { }
        }

        return 0;
    }
}
