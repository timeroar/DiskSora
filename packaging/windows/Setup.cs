using System;
using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;

internal sealed partial class Setup
{
    readonly Window window;
    readonly TextBox folder;
    readonly TextBlock error;
    readonly Border reader;
    bool busy, complete;
    int exitCode = 1;
    TControl Get<TControl>(string name) { return (TControl)window.FindName(name); }
    Button Button(string name) { return Get<Button>(name); }
    CheckBox Check(string name) { return Get<CheckBox>(name); }
    TextBlock Text(string name) { return Get<TextBlock>(name); }

    internal Setup(string initial)
    {
        using (var source = Engine.Resource("layout")) window = (Window)XamlReader.Load(source);
        window.Title = Engine.T("安装 DiskSora", "DiskSora Setup");
        var scale = Math.Min(1, Math.Min(SystemParameters.WorkArea.Width / window.Width, SystemParameters.WorkArea.Height / window.Height));
        window.Width *= scale;
        window.Height *= scale;
        using (var image = Engine.Resource("lake"))
        {
            var bitmap = BitmapFrame.Create(image, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
            Get<Border>("Lake").Background = new ImageBrush(bitmap) {
                Stretch = Stretch.UniformToFill, AlignmentY = AlignmentY.Top
            };
        }
        using (var image = Engine.Resource("wordmark"))
            Get<Image>("Wordmark").Source = BitmapFrame.Create(image, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
        folder = Get<TextBox>("Folder");
        error = Text("Error");
        reader = Get<Border>("Reader");
        Text("Version").Text = "v" + Build.Version + "   ·   Windows x64";
        Text("Tagline").Text = Engine.T("看清磁盘占用，找回可用空间", "Find what takes up space. Make room for more.");
        Text("Location").Text = Engine.T("安装位置", "Install location");
        Text("Space").Text = Engine.T("所需空间  ", "Space required  ") + Math.Ceiling(Build.Bytes / 1048576d) + " MB";
        Text("InstallText").Text = Engine.T("立即安装", "Install now");
        Text("Installing").Text = Engine.T("正在安装 DiskSora", "Installing DiskSora");
        Text("Success").Text = Engine.T("安装完成", "Installation complete");
        Text("Title").Text = Engine.T("DiskSora 许可协议", "DiskSora license");
        Button("Browse").Content = Engine.T("浏览…", "Browse…");
        Button("Terms").Content = Engine.T("《MIT 许可协议》", "MIT License");
        Button("Back").Content = Engine.T("返回安装", "Back to setup");
        Button("Finish").Content = Engine.T("完成", "Finish");
        Button("Reveal").Content = Engine.T("打开安装目录", "Open install folder");
        Button("Minimize").ToolTip = Engine.T("最小化", "Minimize");
        Button("Dismiss").ToolTip = Engine.T("关闭", "Close");
        Check("Consent").Content = Engine.T("我已阅读并同意", "I agree to the");
        Check("Run").Content = Engine.T("运行 DiskSora", "Launch DiskSora");
        Check("Shortcut").Content = Engine.T("创建桌面快捷方式", "Create a desktop shortcut");
        folder.Text = initial;
        folder.TextChanged += delegate { error.Text = ""; };
        using (var source = new StreamReader(Engine.Resource("license"))) Get<TextBox>("License").Text = source.ReadToEnd();
        Get<Grid>("Header").MouseLeftButtonDown += delegate { if (Mouse.LeftButton == MouseButtonState.Pressed) window.DragMove(); };
        Button("Minimize").Click += delegate { window.WindowState = WindowState.Minimized; };
        Button("Dismiss").Click += delegate { window.Close(); };
        window.Closing += (s, e) => { e.Cancel = busy; };
        window.PreviewKeyDown += (s, e) => {
            if (e.Key != Key.Escape) return;
            if (reader.IsVisible) ShowTerms(false);
            else window.Close();
            e.Handled = true;
        };
        Button("Terms").Click += delegate { ShowTerms(true); };
        Button("Back").Click += delegate { ShowTerms(false); };
        Button("Browse").Click += Browse;
        Button("Install").Click += InstallClicked;
        Button("Finish").Click += Finish;
        Button("Reveal").Click += delegate {
            try { Process.Start(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe"), "\"" + folder.Text + "\""); }
            catch (Exception ex) { error.Text = ex.Message; }
        };
    }

    void ShowTerms(bool show)
    {
        reader.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        Get<Grid>("Options").IsEnabled = !show;
        Get<Grid>("Header").IsEnabled = !show;
        Button(show ? "Back" : "Terms").Focus();
    }

    sealed class DialogOwner : System.Windows.Forms.IWin32Window
    {
        public IntPtr Handle { get; private set; }
        internal DialogOwner(Window window) { Handle = new System.Windows.Interop.WindowInteropHelper(window).Handle; }
    }

    void Browse(object sender, RoutedEventArgs e)
    {
        using (var dialog = new System.Windows.Forms.FolderBrowserDialog())
        {
            dialog.Description = Engine.T("选择安装文件夹", "Choose an installation folder");
            dialog.SelectedPath = folder.Text;
            if (dialog.ShowDialog(new DialogOwner(window)) == System.Windows.Forms.DialogResult.OK)
                folder.Text = dialog.SelectedPath;
        }
    }

    void SetPage(string name)
    {
        busy = name == "Busy";
        complete = name == "Done";
        error.Text = "";
        Button("Dismiss").IsEnabled = !busy;
        foreach (string page in new[] { "Options", "Busy", "Done" })
            Get<FrameworkElement>(page).Visibility = page == name ? Visibility.Visible : Visibility.Collapsed;
        if (SystemParameters.ClientAreaAnimation)
        {
            var duration = TimeSpan.FromMilliseconds(220);
            Get<FrameworkElement>(name).BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(0, 1, duration));
            var wave = Get<Border>("Wave");
            var transform = new ScaleTransform(1, 1);
            wave.RenderTransformOrigin = new Point(.5, .5);
            wave.RenderTransform = transform;
            if (busy) transform.BeginAnimation(ScaleTransform.ScaleXProperty,
                new DoubleAnimation(.12, 1, TimeSpan.FromMilliseconds(1050)) {
                    AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever,
                    EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut }
                });
        }
    }

    async void InstallClicked(object sender, RoutedEventArgs e) { await StartInstallation(); }

    async Task StartInstallation()
    {
        if (busy || complete || Check("Consent").IsChecked != true || reader.Visibility == Visibility.Visible) return;
        try
        {
            string target = Engine.Validate(folder.Text, Engine.Previous());
            folder.Text = target;
            Text("Destination").Text = target;
            SetPage("Busy");
            await Task.Run(() => Engine.Install(target, stage => window.Dispatcher.Invoke(() => Text("Stage").Text = stage)));
            SetPage("Done");
            exitCode = 0;
            Button("Finish").Focus();
        }
        catch (Exception ex)
        {
            SetPage("Options");
            error.Text = ex.Message;
            error.ToolTip = ex.Message;
        }
    }

    void ApplyChoices(Action<string, bool> shortcut, Action<string> launch)
    {
        shortcut(folder.Text, Check("Shortcut").IsChecked == true);
        if (Check("Run").IsChecked == true) launch(Path.Combine(folder.Text, "DiskSora.exe"));
    }

    void Finish(object sender, RoutedEventArgs e)
    {
        if (!complete) return;
        try
        {
            ApplyChoices(Engine.DesktopShortcut, path => Process.Start(path));
            window.Close();
        }
        catch (Exception ex) { error.Text = ex.Message; }
    }

    [STAThread]
    static int Main(string[] args)
    {
        bool silent = Array.Exists(args, a => a.Equals("/S", StringComparison.OrdinalIgnoreCase));
        try
        {
            string target = Engine.Target(args);
            if (silent)
            {
                Engine.Install(target, delegate {});
                return 0;
            }
            var setup = new Setup(target);
            setup.window.ShowDialog();
            return setup.exitCode;
        }
        catch (Exception ex)
        {
            if (!silent)
                MessageBox.Show(ex.Message, "DiskSora", MessageBoxButton.OK, MessageBoxImage.Error);
            return 2;
        }
    }
}
