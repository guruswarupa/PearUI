using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Threading;
using PearUI.Core;
using PearUI.MenuBar;
using PearUI.Native;
using PearUI.Themes;
using Windows.Devices.Radios;
using Forms = System.Windows.Forms;

namespace PearUI.ControlCenter;

/// <summary>Drop-down panel with Wi‑Fi, Bluetooth, dark mode, brightness, volume and media controls.</summary>
public partial class ControlCenterWindow : Shell.OverlayWindow
{
    private bool _updating;
    private DateTime _shownAt;
    private DateTime _hiddenAt;
    private readonly DispatcherTimer _refresh = new() { Interval = TimeSpan.FromSeconds(2) };
    // Sliders follow the keyboard volume/brightness keys, so poll them quickly while the panel is open.
    private readonly DispatcherTimer _sync = new() { Interval = TimeSpan.FromMilliseconds(250) };
    private bool _syncing;

    public ControlCenterWindow() : base(Shell.SurfaceKind.Transparent, noActivate: false) // no box behind the cards: each card is its own glass
    {
        InitializeComponent();
        ApplyTileBrushes();
        BuildQuick();
        WireRightClickDetail(WifiRow, DetailKind.Wifi);
        WireRightClickDetail(BluetoothRow, DetailKind.Bluetooth);
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key != System.Windows.Input.Key.Escape) return;
            e.Handled = true;
            if (_detailKind != DetailKind.None) CloseDetail();
            else HidePanel();
        };
        ThemeManager.ThemeChanged += () => Dispatcher.BeginInvoke(ApplyTileBrushes); // follow dark/light switches live
        Deactivated += (_, _) => { if ((DateTime.Now - _shownAt).TotalMilliseconds > 150) HidePanel(); };
        _refresh.Tick += async (_, _) => await RefreshAsync(lightweight: true);
        _sync.Tick += async (_, _) => await SyncSlidersAsync();
        SystemStatus.MediaChanged += () => Dispatcher.BeginInvoke(async () => { if (IsVisible) await RefreshAsync(lightweight: true); });
    }

    private void Stage_Click(object sender, RoutedEventArgs e)
    {
        StageManager.StageManager.Instance.Toggle();
        StageToggle.IsChecked = StageManager.StageManager.Instance.Enabled;
    }

    public void Toggle(Forms.Screen screen)
    {
        if (IsVisible) { HidePanel(); return; }
        // Clicking the menu bar icon deactivates us first; don't immediately reopen.
        if ((DateTime.Now - _hiddenAt).TotalMilliseconds < 250) return;
        ShowPanel(screen);
    }

    // The cards sit on the frosted panel, so they are only lightly tinted.
    private void ApplyTileBrushes()
    {
        bool dark = ThemeManager.IsDark;
        static System.Windows.Media.SolidColorBrush B(byte a, byte r, byte g, byte b) =>
            new(System.Windows.Media.Color.FromArgb(a, r, g, b));
        // The macOS 26 look: round, clear cards with a bright rim, like liquid glass.
        // With no panel behind them the cards have to hold up on their own over any wallpaper, so they are mostly solid.
        static System.Windows.Media.LinearGradientBrush Glass(byte a, System.Windows.Media.Color top, System.Windows.Media.Color bottom) =>
            new(System.Windows.Media.Color.FromArgb(a, top.R, top.G, top.B), System.Windows.Media.Color.FromArgb(a, bottom.R, bottom.G, bottom.B), 90);
        Resources["Brush.Tile"] = dark
            ? Glass(0xEC, System.Windows.Media.Color.FromRgb(0x3A, 0x3D, 0x46), System.Windows.Media.Color.FromRgb(0x24, 0x26, 0x2D))
            : Glass(0xF4, System.Windows.Media.Color.FromRgb(0xFF, 0xFF, 0xFF), System.Windows.Media.Color.FromRgb(0xEE, 0xF0, 0xF5));
        Resources["Brush.TileIcon"] = dark ? B(0x4D, 0xFF, 0xFF, 0xFF) : B(0x26, 0x00, 0x00, 0x00);
        Resources["Brush.SliderTrack"] = dark ? B(0x59, 0xFF, 0xFF, 0xFF) : B(0x33, 0x00, 0x00, 0x00);
        Resources["Brush.Separator"] = dark ? B(0x80, 0xFF, 0xFF, 0xFF) : B(0x55, 0x00, 0x00, 0x00);
        Resources["Brush.CardEdge"] = dark ? B(0x5A, 0xFF, 0xFF, 0xFF) : B(0xB0, 0xFF, 0xFF, 0xFF);   // the bright rim of each card
        Resources["CC.Card"] = new CornerRadius(28);
        Resources["CC.Tile"] = new CornerRadius(22);
    }

    private void ShowPanel(Forms.Screen screen)
    {
        if (_editing) { _editing = false; BuildQuick(); }
        if (_detailKind != DetailKind.None) ResetToMainPanel();
        ApplyTileBrushes();
        double s = Win32.GetScaleForScreen(screen);
        _shownAt = DateTime.Now;
        Show();
        var hwnd = new WindowInteropHelper(this).Handle;
        int w = (int)Math.Ceiling(Width * s);
        Win32.SetWindowPos(hwnd, Win32.HWND_TOPMOST,
            screen.Bounds.Right - w + (int)(6 * s),                                  // the cards end 8 px from the screen edge (14 px of shadow margin)
            screen.Bounds.Top + (int)((MenuBarWindow.BarHeight + 6 - 14) * s), 0, 0, Win32.SWP_NOSIZE);
        Activate();
        Win32.SetForegroundWindow(hwnd);
        _ = RefreshAsync(lightweight: false);
        _refresh.Start();
        _sync.Start();
    }

    public void HidePanel()
    {
        _refresh.Stop();
        _sync.Stop();
        if (_detailKind != DetailKind.None) ResetToMainPanel();
        _hiddenAt = DateTime.Now;
        Hide();
    }

    private async Task RefreshAsync(bool lightweight)
    {
        _updating = true;
        try
        {
            var net = SystemStatus.GetNetwork();
            if (!lightweight)
            {
                var wifi = await SystemStatus.GetRadioStateAsync(RadioKind.WiFi);
                WifiToggle.IsEnabled = wifi != null;
                WifiToggle.IsChecked = wifi == true;

                var bt = await SystemStatus.GetRadioStateAsync(RadioKind.Bluetooth);
                BluetoothToggle.IsEnabled = bt != null;
                BluetoothToggle.IsChecked = bt == true;
                await SyncBrightnessAsync(first: true);
                await RefreshQuickAsync();
            }

            WifiName.Text = net.Connected ? (net.IsWifi ? net.Name ?? Loc.T("Connected") : "Ethernet: " + (net.Name ?? Loc.T("Connected")))
                : WifiToggle.IsChecked == true ? "Not connected" : "Off";

            bool stage = StageManager.StageManager.Instance.Enabled;
            StageToggle.IsChecked = stage;

            FocusToggle.IsChecked = SystemStatus.GetDoNotDisturb();
            DarkToggle.IsChecked = ThemeManager.IsDark; // what PearUI shows, not only what Windows is set to
            FocusSub.Text = FocusToggle.IsChecked == true ? Loc.T("Do Not Disturb") : Loc.T("Off");
            BluetoothSub.Text = !BluetoothToggle.IsEnabled ? Loc.T("Unavailable") : BluetoothToggle.IsChecked == true ? Loc.T("On") : Loc.T("Off");
            DarkSub.Text = DarkToggle.IsChecked == true ? Loc.T("On") : Loc.T("Off");

            SyncVolume();

            var media = await SystemStatus.GetMediaDetailAsync();
            bool hasMedia = media != null && !string.IsNullOrWhiteSpace(media.Title);
            MediaTitle.Text = hasMedia ? media.Title : Loc.T("Not Playing");
            MediaArtist.Text = hasMedia ? media.Artist : "";
            MediaArt.ImageSource = hasMedia ? media.Art : null;
            PlayGlyph.Text = hasMedia && media.Playing ? "" : "";
        }
        finally { _updating = false; }
    }


    // ---------- live slider sync ----------
    private async Task SyncSlidersAsync()
    {
        if (_syncing) return;
        _syncing = true;
        try
        {
            SyncVolume();
            await SyncBrightnessAsync(first: false);
        }
        finally { _syncing = false; }
    }

    private void SyncVolume()
    {
        if (VolumeSlider.IsMouseCaptured) return;
        float v = AudioVolume.GetVolume();
        bool mute = AudioVolume.GetMute();
        VolumeSlider.IsEnabled = v >= 0;
        if (v >= 0) VolumeSlider.Value = Math.Round(v * 100);
        MuteGlyph.Text = mute ? "\uE74F" : "\uE767";
        VolumeSlider.Glyph = VolumeIcon(Math.Max(v, 0) * 100, mute);
    }

    private async Task SyncBrightnessAsync(bool first)
    {
        if (BrightnessSlider.IsMouseCaptured) return;
        int? b = await Task.Run(SystemStatus.GetBrightness); // WMI is slow: keep it off the UI thread
        if (BrightnessSlider.IsMouseCaptured) return;
        BrightnessSlider.IsEnabled = b != null; // external monitors: no brightness control
        if (b != null) { BrightnessSlider.Value = b.Value; _lastBrightness = b.Value; }
    }

    private void Focus_Click(object sender, RoutedEventArgs e)
    {
        SystemStatus.SetDoNotDisturb(FocusToggle.IsChecked == true);
        FocusSub.Text = FocusToggle.IsChecked == true ? Loc.T("Do Not Disturb") : Loc.T("Off");
    }

    private enum DetailKind { None, Wifi, Bluetooth }
    private DetailKind _detailKind = DetailKind.None;
    private int _detailGeneration;
    private long _lastTileRightClickTick;

    private void WireRightClickDetail(FrameworkElement tile, DetailKind kind)
    {
        tile.PreviewMouseRightButtonDown += (_, e) => e.Handled = true;
        tile.ContextMenuOpening += (_, e) => e.Handled = true;
        tile.PreviewMouseRightButtonUp += (_, e) =>
        {
            e.Handled = true;
            long now = Environment.TickCount64;
            if (now - _lastTileRightClickTick < 200) return;
            _lastTileRightClickTick = now;
            OpenDetail(kind);
        };
    }

    private void WifiDetail_Click(object sender, RoutedEventArgs e) => OpenDetail(DetailKind.Wifi);
    private void BluetoothDetail_Click(object sender, RoutedEventArgs e) => OpenDetail(DetailKind.Bluetooth);
    private void DetailBack_Click(object sender, RoutedEventArgs e) => CloseDetail();

    private void DetailSettings_Click(object sender, System.Windows.Input.MouseButtonEventArgs e)
    {
        var kind = _detailKind;
        HidePanel();
        Launch.Settings(kind == DetailKind.Wifi ? "network-wifi" : "bluetooth");
    }

    private void DetailRow_MouseEnter(object sender, System.Windows.Input.MouseEventArgs e)
    {
        if (sender is Border b) b.Background = (System.Windows.Media.Brush)FindResource("Brush.Hover");
    }

    private void DetailRow_MouseLeave(object sender, System.Windows.Input.MouseEventArgs e)
    {
        if (sender is Border b) b.Background = System.Windows.Media.Brushes.Transparent;
    }

    private void ResetToMainPanel()
    {
        _detailGeneration++;
        _detailKind = DetailKind.None;
        DetailPanel.Visibility = Visibility.Collapsed;
        MainPanel.Visibility = Visibility.Visible;
    }

    private void CloseDetail()
    {
        ResetToMainPanel();
        _ = RefreshAsync(lightweight: false);
    }

    private void OpenDetail(DetailKind kind)
    {
        _detailKind = kind;
        int gen = ++_detailGeneration;
        DetailTitle.Text = Loc.T(kind == DetailKind.Wifi ? "Wi‑Fi" : "Bluetooth");
        DetailSettingsText.Text = Loc.T(kind == DetailKind.Wifi ? "Wi‑Fi Settings…" : "Bluetooth Settings…");
        DetailToggle.IsEnabled = kind == DetailKind.Wifi ? WifiToggle.IsEnabled : BluetoothToggle.IsEnabled;
        DetailToggle.IsChecked = kind == DetailKind.Wifi ? WifiToggle.IsChecked : BluetoothToggle.IsChecked;
        MainPanel.Visibility = Visibility.Collapsed;
        DetailPanel.Visibility = Visibility.Visible;
        _ = LoadDetailAsync(kind, gen);
    }

    private async void DetailToggle_Click(object sender, RoutedEventArgs e)
    {
        var kind = _detailKind;
        if (kind == DetailKind.None) return;
        bool on = DetailToggle.IsChecked == true;
        DetailToggle.IsEnabled = false;
        await SystemStatus.SetRadioStateAsync(kind == DetailKind.Wifi ? RadioKind.WiFi : RadioKind.Bluetooth, on);
        await Task.Delay(400);
        if (_detailKind != kind) return;
        DetailToggle.IsEnabled = true;
        int gen = ++_detailGeneration;
        await LoadDetailAsync(kind, gen);
    }

    private async Task LoadDetailAsync(DetailKind kind, int gen)
    {
        DetailList.Children.Clear();
        DetailList.Children.Add(DetailNotice(Loc.T("Loading…")));

        if (kind == DetailKind.Bluetooth)
        {
            var btOn = await SystemStatus.GetRadioStateAsync(RadioKind.Bluetooth);
            if (_detailGeneration != gen || _detailKind != kind) return;
            DetailToggle.IsEnabled = btOn != null;
            DetailToggle.IsChecked = btOn == true;

            if (btOn != true)
            {
                DetailList.Children.Clear();
                DetailList.Children.Add(DetailNotice(Loc.T("Bluetooth is turned off")));
                return;
            }

            List<Shell.NetworkMenus.BtDevice> devices;
            try { devices = await Shell.NetworkMenus.ListBluetoothAsync(); }
            catch { devices = null; }
            if (_detailGeneration != gen || _detailKind != kind) return;

            DetailList.Children.Clear();
            if (devices == null)
            {
                DetailList.Children.Add(DetailNotice(Loc.T("Couldn't list devices")));
                return;
            }
            if (devices.Count == 0)
            {
                DetailList.Children.Add(DetailNotice(Loc.T("No paired devices")));
                return;
            }
            foreach (var d in devices)
            {
                var dev = d;
                DetailList.Children.Add(MakeDetailRow(
                    glyph: "\uE702",
                    title: dev.Name,
                    trailing: dev.Connected ? Loc.T("Connected") : "",
                    active: dev.Connected,
                    onClick: async (row, statusText) =>
                    {
                        row.IsHitTestVisible = false;
                        statusText.Text = "…";
                        await Shell.NetworkMenus.SetBluetoothConnectedAsync(dev, !dev.Connected);
                        if (_detailKind == DetailKind.Bluetooth)
                            await LoadDetailAsync(DetailKind.Bluetooth, ++_detailGeneration);
                    }));
            }
            return;
        }

        // Wi-Fi sub-panel
        var portalTask = PortalCheck.CheckAsync();
        Shell.NetworkMenus.WifiSnapshot snap;
        try { snap = await Shell.NetworkMenus.ListWifiAsync(); }
        catch { snap = null; }
        if (_detailGeneration != gen || _detailKind != kind) return;

        DetailToggle.IsChecked = snap?.RadioOn == true;
        DetailList.Children.Clear();
        if (snap == null)
        {
            DetailList.Children.Add(DetailNotice(Loc.T("Couldn't list networks")));
            return;
        }
        if (!snap.RadioOn)
        {
            DetailList.Children.Add(DetailNotice(Loc.T("Wi‑Fi is turned off")));
            return;
        }
        if (snap.Adapter == null)
        {
            DetailList.Children.Add(DetailNotice(Loc.T("No Wi‑Fi adapter found")));
            return;
        }
        if (snap.Networks.Count == 0)
        {
            DetailList.Children.Add(DetailNotice(Loc.T("No networks found")));
        }
        foreach (var n in snap.Networks)
        {
            var net = n;
            var adapter = snap.Adapter;
            string right = (net.Secured ? "🔒 " : "") + Shell.NetworkMenus.SignalGlyph(net.Bars);
            DetailList.Children.Add(MakeDetailRow(
                glyph: "\uE701",
                title: net.Ssid,
                trailing: right,
                active: net.Connected,
                onClick: async (row, statusText) =>
                {
                    row.IsHitTestVisible = false;
                    statusText.Text = "…";
                    if (net.Connected) adapter.Disconnect();
                    else await Shell.NetworkMenus.ConnectWifiAsync(adapter, net);
                    await Task.Delay(300);
                    if (_detailKind == DetailKind.Wifi)
                        await LoadDetailAsync(DetailKind.Wifi, ++_detailGeneration);
                }));
        }

        if (await Task.WhenAny(portalTask, Task.Delay(350)) == portalTask)
        {
            var portal = await portalTask;
            if (_detailGeneration == gen && _detailKind == DetailKind.Wifi && !portal.Online)
            {
                DetailList.Children.Add(new Border
                {
                    Height = 1,
                    Background = (System.Windows.Media.Brush)FindResource("Brush.Separator"),
                    Opacity = 0.25,
                    Margin = new Thickness(0, 4, 0, 4),
                });
                DetailList.Children.Add(MakeDetailRow(
                    glyph: "\uE71B",
                    title: Loc.T("Sign in to the network…"),
                    trailing: "",
                    active: false,
                    onClick: (_, _) => { HidePanel(); Launch.Open(portal.Page); return Task.CompletedTask; }));
            }
        }
    }

    private TextBlock DetailNotice(string text) => new()
    {
        Text = text,
        FontSize = 11.5,
        Opacity = 0.55,
        Margin = new Thickness(6, 10, 6, 10),
        HorizontalAlignment = HorizontalAlignment.Center,
    };

    private Border MakeDetailRow(string glyph, string title, string trailing, bool active, Func<Border, TextBlock, Task> onClick)
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var badge = new Grid { Width = 26, Height = 26 };
        var circle = new System.Windows.Shapes.Ellipse
        {
            Fill = (System.Windows.Media.Brush)FindResource(active ? "Brush.Accent" : "Brush.TileIcon"),
        };
        var icon = new TextBlock
        {
            Text = glyph,
            Style = (Style)FindResource("Icon"),
            FontSize = 12,
            Foreground = active ? System.Windows.Media.Brushes.White : (System.Windows.Media.Brush)FindResource("Brush.Text"),
        };
        badge.Children.Add(circle);
        badge.Children.Add(icon);

        var nameText = new TextBlock
        {
            Text = title,
            FontSize = 12,
            FontWeight = active ? FontWeights.SemiBold : FontWeights.Normal,
            VerticalAlignment = VerticalAlignment.Center,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Margin = new Thickness(8, 0, 6, 0),
        };
        Grid.SetColumn(nameText, 1);

        var statusText = new TextBlock
        {
            Text = trailing,
            FontSize = 10.5,
            Opacity = active ? 0.8 : 0.55,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(statusText, 2);

        grid.Children.Add(badge);
        grid.Children.Add(nameText);
        grid.Children.Add(statusText);

        var row = new Border
        {
            Child = grid,
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(6, 5, 8, 5),
            Margin = new Thickness(0, 1, 0, 1),
            Background = System.Windows.Media.Brushes.Transparent,
            Cursor = System.Windows.Input.Cursors.Hand,
        };
        row.MouseEnter += DetailRow_MouseEnter;
        row.MouseLeave += DetailRow_MouseLeave;
        row.MouseLeftButtonUp += async (_, e) =>
        {
            e.Handled = true;
            try { await onClick(row, statusText); }
            catch { row.IsHitTestVisible = true; }
        };
        return row;
    }

    // ---------- toggles ----------
    private async void Wifi_Click(object sender, RoutedEventArgs e)
    {
        await SystemStatus.SetRadioStateAsync(RadioKind.WiFi, WifiToggle.IsChecked == true);
        await Task.Delay(400);
        await RefreshAsync(false);
    }

    private async void Bluetooth_Click(object sender, RoutedEventArgs e)
    {
        await SystemStatus.SetRadioStateAsync(RadioKind.Bluetooth, BluetoothToggle.IsChecked == true);
        await Task.Delay(400);
        await RefreshAsync(false);
    }

    private void Dark_Click(object sender, RoutedEventArgs e)
    {
        bool dark = DarkToggle.IsChecked == true;
        SystemStatus.SetSystemDark(dark);
        // The button switches the whole desktop's appearance: PearUI has to follow too, even if its own
        // theme had been pinned to Light or Dark (for example by the welcome tour).
        if (SettingsStore.Current.Theme != "System")
        {
            SettingsStore.Current.Theme = "System";
            SettingsStore.Save();
        }
        ThemeManager.Apply();
        DarkSub.Text = dark ? Loc.T("On") : Loc.T("Off");
    }

    // ---------- sliders ----------
    private int _lastBrightness = -1;

    private void Brightness_Changed(object sender, double value)
    {
        int v = (int)Math.Round(value);
        if (v == _lastBrightness) return;
        _lastBrightness = v;
        Task.Run(() => SystemStatus.SetBrightness(v)); // WMI is slow: keep dragging smooth
    }

    private static string VolumeIcon(double v, bool mute) =>
        mute || v < 1 ? "" : v < 34 ? "" : v < 67 ? "" : "";

    private void Volume_Changed(object sender, double value)
    {
        AudioVolume.SetVolume((float)(value / 100.0));
        MuteGlyph.Text = "";
        VolumeSlider.Glyph = VolumeIcon(value, false);
    }

    private void Mute_Click(object sender, RoutedEventArgs e)
    {
        bool mute = !AudioVolume.GetMute();
        AudioVolume.SetMute(mute);
        MuteGlyph.Text = mute ? "" : "";
        VolumeSlider.Glyph = VolumeIcon(VolumeSlider.Value, mute);
    }

    // ---------- media ----------
    private async void PlayPause_Click(object sender, RoutedEventArgs e) { await SystemStatus.MediaPlayPauseAsync(); await Task.Delay(250); await RefreshAsync(true); }
    private async void Next_Click(object sender, RoutedEventArgs e) { await SystemStatus.MediaNextAsync(); await Task.Delay(400); await RefreshAsync(true); }
    private async void Prev_Click(object sender, RoutedEventArgs e) { await SystemStatus.MediaPreviousAsync(); await Task.Delay(400); await RefreshAsync(true); }

    // ---------- quick tiles ----------
    private readonly Dictionary<QuickTile, ToggleButton> _quick = new();
    private bool _editing;

    private ToggleButton MakeTileButton(QuickTile tile) => new()
    {
        Style = (Style)FindResource("SquareTile"), Tag = Loc.T(tile.Label), Margin = new Thickness(3), Height = 68, ToolTip = Loc.T(tile.FullName ?? tile.Label),
        Content = new TextBlock { Style = (Style)FindResource("Icon"), Text = tile.Glyph, FontSize = 17 },
    };

    /// <summary>A small round button on a tile in edit mode (remove, move, add).</summary>
    private FrameworkElement Chip(string text, string tip, HorizontalAlignment side, Action act)
    {
        var chip = new Border
        {
            Width = 18, Height = 18, CornerRadius = new CornerRadius(9), Cursor = Cursors.Hand, ToolTip = Loc.T(tip),
            Margin = new Thickness(3), HorizontalAlignment = side, VerticalAlignment = VerticalAlignment.Top,
            Background = (System.Windows.Media.Brush)FindResource("Brush.TileIcon"),
            Child = new TextBlock { Text = text, FontSize = 12, FontWeight = FontWeights.Bold, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center },
        };
        chip.MouseLeftButtonUp += (_, e) => { e.Handled = true; act(); };
        return chip;
    }

    private void BuildQuick()
    {
        QuickGrid.Children.Clear();
        QuickAddGrid.Children.Clear();
        _quick.Clear();
        var chosen = QuickTiles.Chosen();
        for (int i = 0; i < chosen.Count; i++)
        {
            var tile = chosen[i];
            int at = i;
            var button = MakeTileButton(tile);
            _quick[tile] = button;
            var cell = new Grid();
            cell.Children.Add(button);
            if (_editing)
            {
                button.IsHitTestVisible = false;
                cell.Children.Add(Chip("\u2212", "Remove", HorizontalAlignment.Right, () => { chosen.RemoveAt(at); QuickTiles.Save(chosen); BuildQuick(); }));
                if (at > 0)
                    cell.Children.Add(Chip("\u2039", "Move left", HorizontalAlignment.Left, () => { (chosen[at - 1], chosen[at]) = (chosen[at], chosen[at - 1]); QuickTiles.Save(chosen); BuildQuick(); }));
            }
            else button.Click += (_, _) => QuickClicked(tile, button);
            QuickGrid.Children.Add(cell);
        }

        QuickEdit.Text = Loc.T(_editing ? "Done" : "Edit Controls");
        QuickEditPanel.Visibility = _editing ? Visibility.Visible : Visibility.Collapsed;
        if (!_editing) { if (IsVisible) _ = RefreshQuickAsync(); return; }

        var unused = QuickTiles.All.Where(t => !chosen.Contains(t)).ToList();
        QuickAddTitle.Visibility = unused.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        foreach (var tile in unused)
        {
            var button = MakeTileButton(tile);
            button.IsHitTestVisible = false;
            button.Opacity = 0.75;
            var cell = new Grid { Background = System.Windows.Media.Brushes.Transparent, Cursor = Cursors.Hand };
            cell.Children.Add(button);
            Action add = () => { chosen.Add(tile); QuickTiles.Save(chosen); BuildQuick(); };
            cell.Children.Add(Chip("+", "Add", HorizontalAlignment.Right, add));
            cell.MouseLeftButtonUp += (_, _) => add();
            QuickAddGrid.Children.Add(cell);
        }
    }

    private void QuickEdit_Click(object sender, MouseButtonEventArgs e)
    {
        _editing = !_editing;
        BuildQuick();
    }

    /// <summary>Reads each toggle's real state (airplane mode, hotspot, location) and greys out the ones this PC cannot do.</summary>
    private async Task RefreshQuickAsync()
    {
        foreach (var (tile, button) in _quick.ToList())
        {
            if (tile.ReadAsync == null) { button.IsChecked = false; continue; }
            var state = await tile.ReadAsync();
            button.IsEnabled = state.Available;
            button.IsChecked = state.On;
            button.ToolTip = $"{Loc.T(tile.FullName ?? tile.Label)}: {state.Sub}";
        }
    }

    private async void QuickClicked(QuickTile tile, ToggleButton button)
    {
        if (tile.SetAsync == null)
        {   // a shortcut: open it and get out of the way
            button.IsChecked = false;
            HidePanel();
            try { tile.Run?.Invoke(); } catch { }
            return;
        }
        bool want = button.IsChecked == true;
        button.IsEnabled = false;
        try { await tile.SetAsync(want); await Task.Delay(500); }
        finally { await RefreshQuickAsync(); button.IsEnabled = true; }
    }

    // ---------- shortcuts ----------
    private void Cast_Click(object sender, RoutedEventArgs e) { CastToggle.IsChecked = false; HidePanel(); Win32.PressKeys(Win32.VK_LWIN, (byte)'K'); }
}
