using System;
using System.IO;
using System.Runtime.InteropServices;
using static TabWheel.Native;

namespace TabWheel;

/// <summary>
/// Click sounds synthesised at startup (no audio files to ship).
/// Played from memory with winmm's PlaySound, which is asynchronous and very low latency.
/// </summary>
internal static class Sounds
{
    private const int Rate = 44100;
    private static GCHandle _tick, _equip, _open;
    public static bool Enabled = true;

    public static void Init()
    {
        _tick = Pin(Wav(MakeTick()));
        _equip = Pin(Wav(MakeEquip()));
        _open = Pin(Wav(MakeOpen()));
    }

    public static void Tick() => Play(_tick);
    public static void Equip() => Play(_equip);
    public static void Open() => Play(_open);

    private static void Play(GCHandle h)
    {
        if (!Enabled || !h.IsAllocated) return;
        PlaySound(h.AddrOfPinnedObject(), IntPtr.Zero, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }

    private static GCHandle Pin(byte[] data) => GCHandle.Alloc(data, GCHandleType.Pinned);

    // Short, bright, mechanical tick for moving between slices.
    private static float[] MakeTick()
    {
        var rng = new Random(7);
        int n = (int)(Rate * 0.035);
        var s = new float[n];
        double lp = 0;
        for (int i = 0; i < n; i++)
        {
            double t = (double)i / Rate;
            double noise = rng.NextDouble() * 2 - 1;
            lp += (noise - lp) * 0.55; // take the harsh edge off the noise
            double click = lp * Math.Exp(-t / 0.0018) * 0.55;
            double ping = Math.Sin(2 * Math.PI * 3900 * t) * Math.Exp(-t / 0.0035) * 0.30;
            double body = Math.Sin(2 * Math.PI * 1250 * t) * Math.Exp(-t / 0.007) * 0.22;
            s[i] = (float)(click + ping + body);
        }
        return s;
    }

    // Heavier double-click with a low thump, for "equip".
    private static float[] MakeEquip()
    {
        var rng = new Random(11);
        int n = (int)(Rate * 0.12);
        var s = new float[n];
        double phase = 0, lp = 0;
        for (int i = 0; i < n; i++)
        {
            double t = (double)i / Rate;
            double f = 110 + 260 * Math.Exp(-t / 0.012);
            phase += 2 * Math.PI * f / Rate;
            double thump = Math.Sin(phase) * Math.Exp(-t / 0.035) * 0.55;

            double noise = rng.NextDouble() * 2 - 1;
            lp += (noise - lp) * 0.5;
            double c1 = lp * Math.Exp(-t / 0.0022) * 0.5;
            double t2 = t - 0.028;
            double c2 = t2 >= 0 ? (lp * Math.Exp(-t2 / 0.003) * 0.4 + Math.Sin(2 * Math.PI * 2600 * t2) * Math.Exp(-t2 / 0.004) * 0.25) : 0;
            s[i] = (float)(thump + c1 + c2);
        }
        return s;
    }

    // Soft airy whoosh when the wheel opens.
    private static float[] MakeOpen()
    {
        var rng = new Random(3);
        double dur = 0.16;
        int n = (int)(Rate * dur);
        var s = new float[n];
        double lp1 = 0, lp2 = 0, phase = 0;
        for (int i = 0; i < n; i++)
        {
            double t = (double)i / Rate;
            double x = t / dur;
            double env = Math.Pow(Math.Sin(Math.PI * Math.Min(1, x * 1.15)), 2);
            double noise = rng.NextDouble() * 2 - 1;
            double k = 0.04 + 0.25 * x; // filter opens up over time
            lp1 += (noise - lp1) * k;
            lp2 += (lp1 - lp2) * k;
            phase += 2 * Math.PI * (260 + 520 * x) / Rate;
            s[i] = (float)((lp2 * 0.9 + Math.Sin(phase) * 0.05) * env * 0.35);
        }
        return s;
    }

    private static byte[] Wav(float[] samples)
    {
        using var ms = new MemoryStream();
        using var w = new BinaryWriter(ms);
        int dataLen = samples.Length * 2;
        w.Write("RIFF"u8.ToArray());
        w.Write(36 + dataLen);
        w.Write("WAVE"u8.ToArray());
        w.Write("fmt "u8.ToArray());
        w.Write(16);
        w.Write((short)1);       // PCM
        w.Write((short)1);       // mono
        w.Write(Rate);
        w.Write(Rate * 2);       // byte rate
        w.Write((short)2);       // block align
        w.Write((short)16);      // bits per sample
        w.Write("data"u8.ToArray());
        w.Write(dataLen);
        foreach (float f in samples)
            w.Write((short)Math.Clamp(f * 32767f, -32768f, 32767f));
        w.Flush();
        return ms.ToArray();
    }
}
