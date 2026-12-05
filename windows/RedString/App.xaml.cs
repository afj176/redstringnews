using Microsoft.UI.Xaml;

namespace RedString;

public partial class App : Application
{
    Window? window;

    public App()
    {
        // English dates and en-US number grouping, the same on Windows, macOS and Linux.
        var english = System.Globalization.CultureInfo.GetCultureInfo("en-US");
        System.Globalization.CultureInfo.DefaultThreadCurrentCulture = english;
        System.Globalization.CultureInfo.DefaultThreadCurrentUICulture = english;
        System.Globalization.CultureInfo.CurrentCulture = english;
        InitializeComponent();
        UnhandledException += (_, e) => Record(e.Exception);
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
        {
            if (e.ExceptionObject is Exception error)
                Record(error);
        };
    }

    static void Record(Exception e)
    {
        try
        {
            var root = Newsroom.Desk.HomeOverride()
                ?? Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "RedStringNews"
                );
            Directory.CreateDirectory(root);
            File.AppendAllText(Path.Combine(root, "crash.log"), $"{DateTime.Now:s}\n{e}\n\n");
        }
        catch (IOException) { }
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        window = new DeskWindow();
        window.Activate();
    }
}
