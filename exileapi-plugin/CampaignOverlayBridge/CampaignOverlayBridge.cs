using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using ExileCore;
using ExileCore.PoEMemory.Components;
using ExileCore.PoEMemory.MemoryObjects;
using ExileCore.Shared.Interfaces;
using ExileCore.Shared.Nodes;

namespace CampaignOverlayBridge;

public sealed class CampaignOverlayBridgeSettings : ISettings
{
    public ToggleNode Enable { get; set; } = new ToggleNode(true);
}

/// <summary>
/// Read-only bridge for PoE Campaign Overlay.
/// Every 100 ms writes the current area and character level to
/// %LOCALAPPDATA%\PoECampaignOverlay\exileapi-state.txt (key=value lines).
/// No input, no automation: it only reports where the player is.
/// </summary>
public sealed class CampaignOverlayBridge : BaseSettingsPlugin<CampaignOverlayBridgeSettings>
{
    private readonly string _statePath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "PoECampaignOverlay",
        "exileapi-state.txt");

    private DateTime _lastWrite = DateTime.MinValue;
    private string _lastError = string.Empty;

    private long _zoneCounter;

    public override void AreaChange(AreaInstance area)
    {
        // counts every zone-in, even re-entering the same area id
        _zoneCounter++;
    }

    public override void OnLoad()
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(_statePath)!);
            LogMessage("Campaign overlay bridge: " + _statePath, 5);
        }
        catch (Exception ex)
        {
            LogError("Campaign overlay bridge startup failed: " + ex.Message);
        }
    }

    public override Job Tick()
    {
        if ((DateTime.UtcNow - _lastWrite).TotalMilliseconds < 100)
        {
            return null;
        }
        _lastWrite = DateTime.UtcNow;
        try
        {
            Write(Read());
            _lastError = string.Empty;
        }
        catch (Exception ex)
        {
            if (ex.Message != _lastError)
            {
                _lastError = ex.Message;
                LogError("Campaign overlay bridge: " + ex.Message);
            }
        }
        return null;
    }

    private List<string> Read()
    {
        var lines = new List<string> { "version=1" };
        var ingame = GameController?.IngameState;
        var data = ingame?.Data;
        if (ingame == null || data == null || !ingame.InGame)
        {
            lines.Add("in_game=0");
            return lines;
        }
        lines.Add("in_game=1");
        lines.Add("zone_seq=" + _zoneCounter.ToString(CultureInfo.InvariantCulture));

        try
        {
            var area = data.CurrentArea;
            if (area != null)
            {
                lines.Add("area_id=" + Clean(area.Id));
                lines.Add("area_name=" + Clean(area.Name));
                lines.Add("act=" + area.Act.ToString(CultureInfo.InvariantCulture));
                lines.Add("is_town=" + (area.IsTown ? "1" : "0"));
                lines.Add("is_hideout=" + (area.IsHideout ? "1" : "0"));
            }
        }
        catch
        {
            // area data can be missing for a moment during a zone transition
        }
        try
        {
            lines.Add("area_level=" + data.CurrentAreaLevel.ToString(CultureInfo.InvariantCulture));
        }
        catch
        {
        }

        try
        {
            var local = data.LocalPlayer;
            var player = local?.GetComponent<Player>();
            if (player != null)
            {
                lines.Add("level=" + player.Level.ToString(CultureInfo.InvariantCulture));
                lines.Add("name=" + Clean(player.PlayerName));
            }
        }
        catch
        {
        }
        return lines;
    }

    private void Write(List<string> lines)
    {
        var temp = _statePath + ".tmp";
        File.WriteAllLines(temp, lines);
        File.Move(temp, _statePath, true);
    }

    private static string Clean(string? value) =>
        (value ?? string.Empty).Replace("\r", " ").Replace("\n", " ").Replace("=", ":");
}
