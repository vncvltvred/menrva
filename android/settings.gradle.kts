pluginManagement {
    // Menrva Mini's build logic (the plugin procraft.mini.build), with Mini's modules below
    if (providers.gradleProperty("procraft.mini").orElse(providers.gradleProperty("procraft.pocket")).orNull == "true") {
        includeBuild("../mini/android/build-logic")
    }
    resolutionStrategy {
        eachPlugin {
            if (requested.id.id == "org.jetbrains.kotlin.plugin.compose") {
                // The marker is a POM. Resolve its implementation without looking for a marker JAR.
                requested.version?.let { useModule("org.jetbrains.kotlin:compose-compiler-gradle-plugin:$it") }
            }
        }
    }
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

@Suppress("UnstableApiUsage")
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "Menrva"
include(":app")
// Menrva Mini's phone interface, in ../mini, as a library with the core as one under it, for
// its own tests (the app compiles the interface's sources itself, and its mini flavor is the
// Menrva Mini download). Built only with -Pprocraft.mini=true (legacy -Pprocraft.pocket=true is also accepted), so the app's builds stay as
// they were.
if (providers.gradleProperty("procraft.mini").orElse(providers.gradleProperty("procraft.pocket")).orNull == "true") {
    for ((name, dir) in listOf("mini-core" to "core", "mini-ui" to "ui")) {
        include(":$name")
        project(":$name").projectDir = file("../mini/android/$dir")
    }
}
