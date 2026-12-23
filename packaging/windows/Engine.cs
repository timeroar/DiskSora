using Microsoft.Win32;
using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Security.Cryptography;

internal static class Engine
{
    const string RegistryPath = @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\DiskSora";
    static readonly string ProgramFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
    internal static readonly bool Chinese = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "zh";
    internal static string T(string zh, string en) { return Chinese ? zh : en; }

    internal static Stream Resource(string name)
    {
        return Assembly.GetExecutingAssembly().GetManifestResourceStream(name);
    }

    internal static string Previous()
    {
        using (var key = Registry.LocalMachine.OpenSubKey(RegistryPath))
        {
            string path = key == null ? null : key.GetValue("InstallLocation") as string;
            return !String.IsNullOrEmpty(path) && File.Exists(Path.Combine(path, "DiskSora.exe")) ? path : null;
        }
    }

    internal static string Target(string[] args)
    {
        // NSIS accepts an unquoted /D= path with spaces as the last argument.
        for (int i = 0; i < args.Length; i++)
            if (args[i].StartsWith("/D=", StringComparison.OrdinalIgnoreCase))
                return String.Join(" ", args, i, args.Length - i).Substring(3);
        return Previous() ?? Path.Combine(ProgramFiles, "DiskSora");
    }

    internal static string Validate(string input, string previous)
    {
        string path = input.Trim().TrimEnd('\\');
        string invalid = T("请选择有效的本地安装目录。", "Choose a valid local installation folder.");
        if (path.Length < 4 || path.Length > 210 || path[1] != ':' || path[2] != '\\')
            throw new IOException(invalid);
        foreach (var part in path.Substring(3).Split('\\'))
        {
            if (part.Length == 0 || part.EndsWith(".") || part.EndsWith(" ") ||
                part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                throw new IOException(invalid);
        }
        path = Path.GetFullPath(path);
        var drive = new DriveInfo(Path.GetPathRoot(path));
        if (!drive.IsReady || drive.DriveType == DriveType.Network || File.Exists(path))
            throw new IOException(invalid);
        if (drive.AvailableFreeSpace < Build.Bytes)
            throw new IOException(T("磁盘空间不足，请更换安装位置。", "Not enough free space on this drive."));
        if (String.Equals(path, previous, StringComparison.OrdinalIgnoreCase) &&
            !File.Exists(Path.Combine(path, "DiskSora.portable"))) return path;
        if (Directory.Exists(path))
            foreach (string item in Directory.EnumerateFileSystemEntries(path))
                throw new IOException(T("请使用空文件夹，避免覆盖已有文件。", "Choose an empty folder to keep existing files safe."));
        return path;
    }

    internal static void Install(string folder, Action<string> stage)
    {
        string target = Validate(folder, Previous());
        stage(T("正在准备安装文件", "Preparing installation files"));
        // The elevated engine is never written to a shared, user-writable temp folder.
#if SETUP_TEST
        string staging = Path.GetDirectoryName(target);
#else
        string staging = ProgramFiles;
#endif
        string engine = Path.Combine(staging, "DiskSora-" + Guid.NewGuid().ToString("N") + ".exe");
        var output = new FileStream(engine, FileMode.CreateNew, FileAccess.Write, FileShare.None);
        try
        {
            using (output)
            using (var input = Resource("engine"))
                input.CopyTo(output);
            stage(T("正在解压文件并写入安装目录", "Extracting files to the installation folder"));
            var start = new ProcessStartInfo(engine, "/S /D=" + target) {
                UseShellExecute = false, WorkingDirectory = staging
            };
            using (var process = Process.Start(start))
            {
                process.WaitForExit();
                if (process.ExitCode != 0)
                    throw new IOException(T("安装未完成，请关闭 DiskSora 并检查目录权限。", "Close DiskSora and check permissions for the folder."));
            }
            stage(T("正在校验安装文件", "Verifying installed files"));
            using (var sha = SHA256.Create())
            using (var stream = File.OpenRead(Path.Combine(target, "DiskSora.exe")))
            {
                var hash = BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "");
                if (hash != Build.Hash || !File.Exists(Path.Combine(target, "uninstall.exe")))
                    throw new IOException(T("安装文件校验失败，请重新安装。", "File verification failed. Please reinstall."));
            }
        }
        finally { File.Delete(engine); }
    }

    internal static void SetShortcut(string start, string desktop, bool create, bool owned)
    {
        if (create) File.Copy(start, desktop, owned);
        else if (owned) File.Delete(desktop);
    }

    internal static void DesktopShortcut(string folder, bool create)
    {
        string start = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms), "DiskSora.lnk");
        string desktop = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonDesktopDirectory), "DiskSora.lnk");
        using (var key = Registry.LocalMachine.OpenSubKey(RegistryPath, true))
        {
            if (key == null || !String.Equals(key.GetValue("InstallLocation") as string, folder, StringComparison.OrdinalIgnoreCase))
                throw new IOException(T("安装位置已变化。", "Installation folder has changed."));
            bool owned = Object.Equals(key.GetValue("DesktopShortcut"), 1);
            SetShortcut(start, desktop, create, owned);
            key.SetValue("DesktopShortcut", create ? 1 : 0, RegistryValueKind.DWord);
        }
    }
}
