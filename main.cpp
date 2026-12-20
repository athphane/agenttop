#include <QGuiApplication>
#include <QIcon>
#include <QJsonDocument>
#include <QProcess>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickWindow>
#include <QQuickStyle>
#include <QTimer>
#include <QSysInfo>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    app.setApplicationName("Agenttop");
    app.setDesktopFileName("agenttop");
    const auto dir = app.applicationDirPath() + "/";
    app.setWindowIcon(QIcon(dir + "agenttop.svg"));
    QQuickStyle::setStyle("Basic");
    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty("machine", QSysInfo::machineHostName());
    engine.load(QUrl::fromLocalFile(dir + "Main.qml"));
    if (engine.rootObjects().isEmpty()) return 1;
    auto win = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    QProcess sampler;
    sampler.setProcessChannelMode(QProcess::ForwardedErrorChannel);
    QTimer stale;
    stale.setSingleShot(true);
    QObject::connect(&stale, &QTimer::timeout, win, [win] {
        win->setProperty("problem", "Waiting for fresh data");
    });
    QObject::connect(&sampler, &QProcess::readyReadStandardOutput, win, [&] {
        while (sampler.canReadLine()) {
            auto frame = QJsonDocument::fromJson(sampler.readLine());
            if (!frame.isObject()) continue;
            win->setProperty("problem", "");
            win->setProperty("incoming", frame.toVariant());
            stale.start(5000);
        }
    });
    auto stopped = [&] {
        stale.stop();
        win->setProperty("problem", "Sampler offline · retrying");
        QTimer::singleShot(3000, &sampler, [&] {
            if (sampler.state() == QProcess::NotRunning) sampler.start();
        });
    };
    QObject::connect(&sampler, &QProcess::finished, win, stopped);
    QObject::connect(&sampler, &QProcess::errorOccurred, win, [&](QProcess::ProcessError error){
        if (error == QProcess::FailedToStart) stopped();
    });
    sampler.start("/usr/bin/python3", {"-I", dir + "monitor.py"});
    // Optional offscreen capture of this window for local layout checks.
    if (qEnvironmentVariableIsSet("AGENTTOP_CAPTURE")) {
        win->resize(qEnvironmentVariableIntValue("AGENTTOP_WIDTH") ?: 1320,
                    qEnvironmentVariableIntValue("AGENTTOP_HEIGHT") ?: 850);
        win->setProperty("processView", qEnvironmentVariableIsSet("AGENTTOP_PROCESSES"));
        win->setProperty("activityView", qEnvironmentVariableIsSet("AGENTTOP_ACTIVITY"));
        win->setProperty("orbitView", !(qEnvironmentVariableIsSet("AGENTTOP_PROCESSES") || qEnvironmentVariableIsSet("AGENTTOP_ACTIVITY") || qEnvironmentVariableIsSet("AGENTTOP_MONITOR")));
        if (qEnvironmentVariableIsSet("AGENTTOP_FILES")) win->setProperty("detailTab", "files");
        QTimer::singleShot(qEnvironmentVariableIntValue("AGENTTOP_DELAY") ?: 2500, win, [&] {
            app.exit(win->grabWindow().save(qEnvironmentVariable("AGENTTOP_CAPTURE")) ? 0 : 1);
        });
    }
    int result = app.exec();
    sampler.disconnect();
    sampler.terminate();
    if (!sampler.waitForFinished(1000)) sampler.kill();
    return result;
}
