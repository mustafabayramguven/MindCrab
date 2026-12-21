pluginManagement {
    repositories {
        google()
        // Google's mirror of Maven Central: CI runners get rate-limited (429) by Central.
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        // Google's mirror of Maven Central: CI runners get rate-limited (429) by Central.
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
    }
}
rootProject.name = "MindCrab"
include(":app")
include(":daycrab")
