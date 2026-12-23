// Included only in the unelevated test binary. Never register an app or start DiskSora.
using System;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

internal sealed partial class Setup
{
    private static void Require(bool condition, string message)
    {
        if (!condition) throw new Exception(message);
    }

    void Capture(string path)
    {
        var root = (FrameworkElement)window.Content;
        var size = new Size(680, 478);
        root.Measure(size);
        root.Arrange(new Rect(size));
        root.UpdateLayout();
        var bitmap = new RenderTargetBitmap(680, 478, 96, 96, System.Windows.Media.PixelFormats.Pbgra32);
        bitmap.Render(root);
        var png = new PngBitmapEncoder();
        png.Frames.Add(BitmapFrame.Create(bitmap));
        using (var file = File.Create(path)) png.Save(file);
    }

    internal async Task Verify(string dir)
    {
        Capture(Path.Combine(dir, "start.png"));
        Require(Check("Consent").IsChecked == true && Button("Install").IsEnabled, "Consent default");
        Check("Consent").IsChecked = false;
        Require(!Button("Install").IsEnabled, "Unchecked consent must disable installation");
        Check("Consent").IsChecked = true;
        ShowTerms(true);
        Require(!Button("Install").IsEnabled && Get<TextBox>("License").Text.Contains("MIT License"), "License reader");
        Capture(Path.Combine(dir, "license.png"));
        ShowTerms(false);
        string target = Path.Combine(dir, "自定义 安装目录");
        Require(Engine.Target(new[] { "/S", "/D=" + Path.Combine(dir, "自定义"), "安装目录" }) == target, "Custom path");
        folder.Text = dir;
        await StartInstallation();
        Require(!complete && error.Text.Length > 0, "Non-empty folder");
        folder.Text = target;
        var task = StartInstallation();
        Require(busy, "Installation must enter busy state");
        await Task.Delay(300);
        if (busy) Capture(Path.Combine(dir, "installing.png"));
        await task;
        Require(complete && exitCode == 0, "Installation failed " + error.Text);
        Require(Check("Run").IsChecked == true && Check("Shortcut").IsChecked == true, "Finish defaults");
        Require(!File.Exists(Path.Combine(target, "DiskSora.portable")), "Portable marker");
        Require(File.ReadAllText(Path.Combine(target, "NOTICE")).Contains("LGPL-2.1"), "Distribution notice");
        foreach (string name in new[] { "Windows-dependencies.txt", "Third-party.txt", "MPL-2.0.txt", "rawler-LGPL-2.1.txt", "Sources.zip" })
            Require(new FileInfo(Path.Combine(target, "licenses", name)).Length > 0, "Missing license material: " + name);
        Require(Engine.Validate(target, target) == target, "Upgrade path");
        await Task.Delay(300);
        Capture(Path.Combine(dir, "finish.png"));
        string link = Path.Combine(dir, "TestDesktop.lnk");
        Action<string, bool> shortcut = (location, create) =>
            Engine.SetShortcut(Path.Combine(location, "TestStart.lnk"), link, create, File.Exists(link));
        string launched = null;
        ApplyChoices(shortcut, file => launched = file);
        Require(File.Exists(link) && launched == Path.Combine(target, "DiskSora.exe"), "Default actions");
        Check("Shortcut").IsChecked = Check("Run").IsChecked = false;
        ApplyChoices(shortcut, file => { throw new Exception("Unexpected launch"); });
        Require(!File.Exists(link), "Unchecked shortcut");
    }
}

internal static class SetupTests
{
    [STAThread]
    static int Main(string[] args)
    {
        string dir = AppDomain.CurrentDomain.BaseDirectory;
        Thread.CurrentThread.CurrentUICulture = new CultureInfo(args[0]);
        var dispatcher = Dispatcher.CurrentDispatcher;
        int code = 1;
        dispatcher.InvokeAsync(async () => {
            try
            {
                var setup = new Setup(@"C:\Program Files\DiskSora");
                await setup.Verify(dir);
                code = 0;
            }
            catch (Exception e) { File.WriteAllText(Path.Combine(dir,"failure.log"), e.ToString()); }
            finally { dispatcher.InvokeShutdown(); }
        });
        Dispatcher.Run();
        return code;
    }
}
