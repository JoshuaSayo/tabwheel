using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;

namespace TabWheel;

internal sealed class PinnedApp
{
    public string Path { get; set; } = "";
    public string Name { get; set; } = "";
}

internal sealed class Settings
{
    public bool Sounds { get; set; } = true;
    /// <summary>Accent colour of the highlighted slice, as #RRGGBB.</summary>
    public string Accent { get; set; } = "#4FA3FF";
    /// <summary>Wheel outer radius in DIPs.</summary>
    public double Radius { get; set; } = 250;
    public List<PinnedApp> Pinned { get; set; } = new();

    public static string Folder => System.IO.Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "TabWheel");

    public static string FilePath => System.IO.Path.Combine(Folder, "settings.json");

    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true };

    public static Settings Load()
    {
        try
        {
            if (File.Exists(FilePath))
                return JsonSerializer.Deserialize<Settings>(File.ReadAllText(FilePath), Json) ?? new Settings();
        }
        catch { /* corrupt file: fall back to defaults */ }
        return new Settings();
    }

    public void Save()
    {
        try
        {
            Directory.CreateDirectory(Folder);
            File.WriteAllText(FilePath, JsonSerializer.Serialize(this, Json));
        }
        catch { }
    }
}
