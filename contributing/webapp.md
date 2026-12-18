# How to setup your development's environment for Rudder's web application

## Synopsis
This is a **straightforward guide** aims to setup all tools and settings on a Linux OS, to be able to modify Rudder source code and to test it locally. Please follow this guide step by step. If you want to learn more about the tools feel free to read the document link to it !

> Note: the documentation is written for linux ubuntu, with `apt`, of course you are free to use another os and his own package manager.

## Requirements for your machine
- Vagrant
- Virtual Box and Oracle VM VirtualBox Extension pack
- IntelliJ
- OpenJDK latest LTS
- git
- netstat

## Part 0 : Installation of required packages and software

### VirtualBox installation

Run `sudo apt install virtualbox` in a terminal.

### Vagrant installation

Follow the Vagrant install tutorial https://developer.hashicorp.com/vagrant/install.

Clone the rudder-tests repository :  https://github.com/Normation/rudder-tests/
Then, in rudder-tests/Vagrantfile , fill the `DOWNLOAD_USER` and `DOWNLOAD_PASSWORD` fields with your license credentials.
```
$DOWNLOAD_USER="<user>"
$DOWNLOAD_PASSWORD="<password>"
```

### Intellij IDEA installation

- Download Intellij IDEA: https://www.jetbrains.com/idea/download/?section=linux
- Install Intellij in `/usr/local/bin`
- Run `/usr/local/bin/<intellij path>/bin/idea.sh`
- Create a command line launcher by going running `Create a command line launcher...` from the `Tools` menu
- Edit `~/.bashrc` and add Intellij bin path to `$PATH`, save and close `.bashrc`

> [!TIP]
> This is an example of path to add in the .bashrc file `export $PATH="/usr/local/bin/idea-IC-252.25557.131/bin:$PATH"`

- Source `.bashrc` to update `$PATH` running `source ~/.bashrc` in your terminal
- Check if the `$PATH` is properly updated by running `echo $PATH` you should the idea path. For instance:
```
echo $PATH
/usr/local/bin/idea-IC-252.25557.131/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/usr/games:/usr/local/games:/snap/bin:/snap/bin
```

> [!NOTE]
> ✅ Congrats! You can start Intellij in command line from anywhere by executing `idea` in a terminal.


- Create a Desktop entry by running `Create a desktop entry...` from the `Tools` menu, see https://youtrack.jetbrains.com/articles/SUPPORT-A-56/How-to-handle-Switch-to-a-native-launcher-notification


> [!NOTE]
> ✅ Congrats! Now you can exit IDEA and start it from the system menu. 
> If a new menu entry is not shown, restart your login session.


### Install a jdk

Install a recent JDK, the latest LTS version should be fine. Ensure that it's really a JDK, not only the 
Java runtime (JRE). 

> [!TIP]
> Avoid using `apt` to install an open jdk, the jdk packaged by ubuntu do not work (strange behaviors compiling rudder webapp).

> [!TIP]
> Suggestion: see `sdkman` for a handy open source java installer.

Run `java -version` to validate

### ldap apache directory studio installation

> [!IMPORTANT]
> A jre is required

Download and install `ApacheDirectoryStudio`. https://directory.apache.org/studio/download/download-linux.html#verifyIntegrity in `/usr/local/bin`.
Add `/usr/local/bin/ApacheDirectoryStudio` path in the `$PATH` variable of the `~/.barshrc` file.

Run `ApacheDirectoryStudio`

![img_2.png](img_2.png)

> [!NOTE]
> ✅ Congrats! You succeed to run `ApacheDirectoryStudio`


### Rudder Test framework (RTF) installation

The rudder test framework is mainly used to start virtual machines in order to test rudder in real life conditions or to test the rudder running on your own machine (dev mode).</br>

Please follow these [steps](https://github.com/Normation/rudder-tests#rudder-tests) to install Rudder Test framework

Follow these instructions to  [rudder-api-client](https://github.com/Normation/rudder-api-client) then create a symlink in `rudder-tests` :

```
ln -s <rudder-api-client directory's path>
```
Run `./rtf` will validate `virtualbox` and `vagrant` are running properly.
Pick an existing platform in `rudder-tests/platforms` for instance `debian13` (choose the latest version and drop the extension file) and run:
```
cd ~/Workspace/rudder-tests
./rtf platform setup debian<latest>
```

> [!WARNING]
> Pitfall: maybe you will need to disable the secure boot in the bios

> [!WARNING]
> Pitfall: maybe you will need to update the address used to be within the allowed ranges and run the command again if the IP address configured for the host-only network is not within the allowed ranges.
> 
> 
> Valid ranges can be modified in the `/etc/vbox/networks.conf` file.
> 
> For more information including valid format see:
> https://www.virtualbox.org/manual/ch06.html#network_hostonly


> [!WARNING]
> Pitfall: When running ./rtf
> 
> ```
> Stderr: Warning: program compiled against libxml 212 using older 209
> ```
> 
> If you have this error the version of ubuntu and virtualbox are probably incompatible. Maybe you downloaded a .deb file from the website not compatible with your system.
> 
> If so remove the .deb:
> ```
>  ps aux | grep -i vbox
>  sudo apt purge virtualbox-<version>
>  sudo apt install virtualbox
> ```
> You can also update your system.



![img.png](img.png)

Run `VirtualBox`, you should see 3 virtual machines running.


> [!NOTE]
> ✅ Congrats! You succeed to run `./rtf` which validates `virtualbox` and `vagrant`. 
> Now let's go further and see how to configure `rudder-tests` for your needs.


## Part 1 : Setup `rudder-tests` and `rudder` local environment

### Setup virtual machines for testing

#### Platform description file

The platform description file is the input to `rtf setup` command so `rtf` can start virtual machines with server, agents, os and rudder version described. </br>

Go into the cloned `rudder-tests` github repository. The directory `rudder-tests/platforms/` contains examples of platform configurations.
Please read https://github.com/Normation/rudder-tests#adding-a-platform-or-an-os for further information.

Create a `<dev_env_name>.json` file in `./platform/` and put your platform's configuration in it.

> NOTE: The dev.json platform is well-suited for tests in a developer environment, but some additional steps are required in order to configure it properly. These steps are described in the "Developer platform configuration" section.

> [!IMPORTANT]
> The character dot : `.` is not allowed in the name of the file except for the extension `.json` or it doesn't work properly.

Here is the most minimalistic example of a functional configuration:

```json
{
  "default":{ "run-with": "vagrant", "rudder-version": "6.0",
  "system": "debian9", "inventory-os": "debian" },
  "server": { "rudder-setup": "dev-server" }
}
```
Depending on your needs, a relay and some agents can be added:
```json
...
  "relay":  { "rudder-setup": "relay" },
  "agent1": { "rudder-setup": "agent", "system" : "debian8", "server": "relay" },
  "agent2": { "rudder-setup": "agent", "system" : "debian7" },
...
```

> Note: you will not be able to access Rudder at this stage, you will need to set up and run Rudder through IntelliJ to be able to access it locally, see [Part 2](#part-2--setup-workspace-development-with-intellij-and-maven).

When your file is ready, you will have to create and prepare the box by running :
```
./rtf platform setup <env's name>
```
> Important note: always do either:
- `./rtf platform setup <env's name>` from the `rudder-tests` folder, or
- `vagrant up <VM_id>`. The `<VM_id>` can be found by doing `vagrant global-status` as the user that created the VM in the first place

Some test environment run a postgresql database. The default port of postgresql is `5432` and the default port forwarded is `15432`.
Now you can test that the environment is working by netstat shows some connection on the port `15432`:
```
sudo netstat -laputn | grep 15432
```
The output should be:
```
tcp        0      0 0.0.0.0:15432           0.0.0.0:*               LISTEN
```
You can find the port number back in the Vagrantfile.

> For an eventual later use: this will not be necessary in this guide, but if you want to connect to the box, use (in `rudder-test` directory) :
```
vagrant ssh <env-name>_server
```
> [!NOTE]
> ✅ Congrats! You succeed to start your own test environment.

#### Test LDAP connection

> Goal: connect `ApacheDirectoryStudio` to the ldap running in the virtual machine started with `rtf`

1. Connect to your vagrant box env, in `rudder-tests` directory :
```
vagrant ssh <env-name>_server
```

2. In vagrant box, find in `/opt/rudder/etc/openldap/slapd.conf` the two lines starting with `rootdn` and `rootpw` and keep them for the next section, those value are gonna be useful to configure the ldap connection.
   rootdn should look like that :
   `rootdn   "cn=Manager,cn=rudder-configuration"`

> [!TIP]
> You have to open the file with a root user, or you will see an empty file which is totally confusing.

3. Run Apache Directory Studio (installed in Part 0)
4. in _LDAP -> New Connection_
- define a connection's name
- Hostname : localhost
- Port : 1389

Click on _Check Network Parameter_, a windows should appear and tell you that the connection was established successfully
if so click on next

![LDAP connection](LDAP_connection.png)

3. Complete with following parameters :
- Bind DN or user : `cn=Manager,cn=rudder-configuration` (`rootdn` parameter from previous step)
- Bind password : the `rootpw` value
  click on Check the Authentication, it should be a success, click on apply and close if so
  ![LDAP Authentication](LDAP_auth.png)

Your LDAP connection is now working!



### Setup the rudder webapp local environment (on your own machine)

Meaning following steps are to be executed on your machine, not on the created VM
unless specified otherwise, the place repos are cloned is not important. Maybe keep them together in `~/rudder/<repos>`.

#### Create potentially missing files and add permission

1. Create necessary groups

```
sudo groupadd rudder
sudo groupadd rudder-policy-reader
sudo usermod -a -G rudder <username>
sudo usermod -a -G rudder-policy-reader <username>
```

Please note that this change will need to start a new shell or session to be taken into account


2. Create some file for the webapp:
```
mkdir -p /var/rudder/inventories/incoming \
    /var/rudder/share \
    /var/rudder/inventories/accepted-nodes-updates \
    /var/rudder/inventories/received \
    /var/rudder/inventories/failed \
    /var/rudder/configuration-repository/campaigns/ \
    /var/log/rudder/core \
    /var/log/rudder/compliance/ \
    /var/rudder/run/ 
    
touch /var/log/rudder/core/rudder-webapp.log \ 
    /var/log/rudder/compliance/non-compliant-reports.log \
    /var/rudder/run/api-token 
```

3. Add permissions
```
sudo chown -R <username> /var/rudder/
sudo chown -R <username> /var/log/rudder
sudo chgrp -R rudder /var/rudder/configuration-repository
sudo chmod -R 770 /var/rudder/share
```

#### Synchronize techniques

One of `rudder` use cases is about making changes in yaml configurations, by using a user interface or by editing the yaml file.
In order to keep track of the changes made in the configuration files and to keep a history, a local git repository is needs to be set up to be accessed by the `rudder` application : `/var/rudder/configuration-repository/`



1. Clone rudder-techniques repo by :
```
git clone https://github.com/Normation/rudder-techniques.git
```
2. Move technique's directory to `/var/rudder/configuration-repository/`
```
sudo cp -r rudder-techniques/techniques /var/rudder/configuration-repository/
git init /var/rudder/configuration-repository/
```

These steps get you the base techniques. To sync it:
3. git add and commit techniques directory in `/var/rudder/configuration-repository/`
```
git add techniques/
git commit -m "techniques first commit"
```

4. Synch /var/rudder/configuration-repository/techniques with remote directory rudder-techniques/techniques

If in case a change would happen in `rudder-techniques` remote repository
```
git pull ~/<workspace>/rudder-techniques/techniques
rsync -r ~/<workspace>/rudder-techniques/techniques /var/rudder/configuration-repository
```

Reload the technique tree from the webapp UI following the path `Administration > Maintenance > Technique Tree` then click button `Reload Techniques`

> [!TIP]
> You can check the new techniques are taken in account running `rudder agent run`
> 
> You should see some logs for instance setting up a dummy technique named `ls technique`
>
>       $rudder agent run
>       ...
>       E| repaired      ls_technique              Command execution         ls                 Execute command ls was repaired


But in practice, you'll probably never have to do this, because `~/<workspace>/rudder-techniques/techniques` almost never change

> [!WARNING]
> The system techniques changed in 9.2 !

#### Developer platform configuration

A "developer" platform is already included in the rudder-tests repository at path `rudder-tests/platforms/dev.json` . This environment is well-suited for developer testing needs. However, some additional configuration steps are required to configure this environment properly. These steps are described below.

Clone https://github.com/Normation/rudder-tests

In rudder-test, run : `$ ./rtf setup platform dev`

The difficult part in this dev environment is to make agents communicate with the server on a virtual machine, and with the webapp deployed on a local jetty server.
There are a couple actions to do on the dev server to be able to use the webapp properly.

- Synchronize the techniques 


- Handle plugin relay issues

The plugin relay should be installed automatically when setting up the platform with the command `./rtf setup platform dev`. If the relay doesn't work properly, something probably went wrong when setup, so you should destroy the vm and create another one.



- Set some rights to the vagrant shared directory for reports, inventory and so on

```
vagrant ssh dev_server
sudo su
chmod 777 /var/rudder/inventories
cd /var/rudder/inventories
chmod 777 accepted-nodes-updates failed historical incoming received
```

```
rudder agent run
```



Start the webapp with Jetty. If you navigate to the "Pending Nodes" page, you should be able to see your nodes in the table and accept them one by one. From there on, your newly accepted nodes should appear in the "Nodes" page.

- Specific configuration so the server can accept the nodes

The particular architecture of the dev environment requires a specific configuration to be able to accept nodes.
Some hooks need to be installed on the local machine to let the nodes access to the policies generated by the webapp.

![Development environment architecture](dev-env-hooks.png)

  - Make sure the directories /var/rudder/<what-is-needed> are vagrant share directories, this way the webapp can generate policies locally and nodes will be able to get policies on the vm.

The webapp is running on the local machine and uses a configuration (`-Drudder.configFile=<config-file-path>`) file with postgresql port number value 15432. 
The relayd configuration is generated base on this configuration file but as relayd is deployed on the same machine as postgresql it should use the port 5432.

![Development environment architecture](dev-env-postgresql.png)

  - Change postgresql port

The next step is to change the postgresql port number and make the file immutable otherwise, this file will be overwritten by the next agent run (as would be the case in a "normal" environment).

    sed -i 's/15432/5432/g' /opt/rudder/etc/relayd/main.conf
    chattr +i /opt/rudder/etc/relayd/main.conf 



> NOTE: because /opt/rudder/etc/relayd/main.conf is now immutable, all subsequent agent runs will output at least one error :
> 
>     E| error         rudder-service-relayd     Rudder-relayd service     Configuration      Build file /opt/rudder/etc/relayd/main.conf from mustache template /var/rudder/cfengine-community/inputs/rudder-service-relayd/1.0/common/relayd.conf.tpl  could not be repaired
> 
> This error can be ignored entirely.


After that, you can restart the apache2 and rudder-relayd services. Check their status to ensure that they are both active and running.

> NOTE: At any point, you can check the apache logs and the relayd logs to check for errors :
> 
>     check apache logs : 
>     $ less -f /var/log/apache2/error.log
>     check relayd logs : 
>     $ journalctl -u rudder-relayd

  - Fix certificate issues

If you face certificate issues in `agent run` logs and/or if node reports do not reach the server, then the file that contains node certificates on the server (`/var/rudder/lib/ssl/shared/allnodescerts.pem`) might not be up to date. You might want to try to copy the certificate local file on the dev_server:
```
vagrant upload /var/rudder/lib/ssl/shared/allnodescerts.pem dev_server
vagrant ssh dev_server
sudo su
mv allnodescerts.pem /var/rudder/lib/ssl/shared/
```

  - Send inventory from each node

After that, each node should be able to send inventory to the server and be added as pending node.
```
rudder agent inventory
```

> [!NOTE]
> You should see the nodes in the pending nodes table in the web application and accept them from the ui.
> 
> ✅ Congrats, you have a now a full setup running with server and nodes able to send reports and inventories.

---

  - Setup `20-mv-policies` hook
    
    - Set the property `command.with.sudo=false` in the file `configuration-rudder.properties` used to run the local jetty.
    - Setup the hook `20-mv-policies` locally otherwise, the nodes won't be able to fetch the generated policies
      - Copy the hook [20-mv-policies](https://github.com/P4uline/rudder/blob/0f48874405867bdfef52784a1e4e2bdaf9900a16/webapp/sources/rudder/rudder-core/src/main/resources/hooks.d/policy-generation-finished/20-mv-policies) in `/opt/rudder/etc/hooks.d/policy-generation-finished/20-mv-policies` on your machine
      - Set the hook executable
      - The webapp should be able to generate the policies in the right place so the nodes could benefit of 
      
> [!NOTE] 
> How to validate the hook is working
> - Create a new technique
> - You should see the technique in the shared dir `ls -lh /var/rudder/share/root/rules/cfengine-community/`
> - Run policy generation from webapp
> - The technique should be copied in the input dir by the hook `ls -lh /var/rudder/cfengine-community/inputs`
> 
> ✅ Congrats the hook works properly

    
  - Setup `40-nodelist-relay-configuration` hook
    - Save the hook in file in a file in `/opt/rudder/etc/hooks.d/policy-generation-finished/40-nodelist-relay-configuration`
    - Modify the hook with the path of your workspace
    - Set the hook executable
    - The webapp should be able to generate the nodelists.json file with all nodes and setup the relayd configuration.

```bash
#!/bin/sh

# Hooks parameter are passed by environment variable:
#
# - RUDDER_GENERATION_DATETIME       : generation datetime: ISO-8601 YYYY-MM-ddTHH:mm:ss.sssZ date/time that identify that policy generation.
# - RUDDER_END_GENERATION_DATETIME   : generation end time: ISO-8601 YYYY-MM-ddTHH:mm:ss.sssZ date/time when the generation ended (minus these hooks)
# - RUDDER_NODE_IDS_PATH             : path to a sourceable file with variable RUDDER_NODE_IDS containing a bash array of node id updated
#                                      during the process, or the empty array if no nodes were updated.
# - RUDDER_NUMBER_NODES_UPDATED      : integer >= 0; number of nodes updated (could be found by counting $RUDDER_NODE_IDS)
# - RUDDER_ROOT_POLICY_SERVER_UPDATED: 0 if root was updated, anything else if not

# Copy nodeslist.json to its final destination and reload relayd

cp /var/rudder/share/root/rules/cfengine-community/rudder-service-relayd/1.0/relay/nodeslist.json /var/rudder/lib/relay/
cd ~/<Workspace>/rudder-tests && vagrant ssh dev_server -c "sudo /opt/rudder/bin/rudder relay reload -p"
```
  - Setup `91-compress-linux-policies` hook
    - Save the hook in file in a file in `/opt/rudder/etc/hooks.d/policy-generation-node-finished/91-compress-linux-policies`
    - Set the hook executable
    - The webapp should be able to execute

```bash
#!/bin/sh

# Hooks parameter are passed by environment variable:
#
# - RUDDER_GENERATION_DATETIME: generation datetime: ISO-8601 YYYY-MM-ddTHH:mm:ss.sssZ date/time that identify that policy generation start
# - RUDDER_NODEID             : the nodeId
# - RUDDER_POLICIES_DIRECTORY : policies directory (for ex for nodes under root: /var/rudder/share/$RUDDER_NODEID/rules/$AGENT_NAME)
# - RUDDER_AGENT_TYPE         : agent type ("cfengine-nova" or "cfengine-community")

ARCHIVE_NAME=rudder.tar.bz2
# archive is directly under "rules" directory
ARCHIVE_PATH="${RUDDER_POLICIES_DIRECTORY}/.."

if [ -z "${RUDDER_POLICIES_DIRECTORY}" ]; then
  #bad rules.new directory
  echo "The directory for node ${RUDDER_NODEID} new policies is empty"
  exit 1;
else
  case "${RUDDER_AGENT_TYPE}" in
    "cfengine-community")
      # Go to the folder to prevent storing the full path
      cd  ${ARCHIVE_PATH}

      # Create the archive first in a part file, then move it to avoid partial archives to be downloaded.
      # The archive is created in /var/rudder/${RUDDER_NODEID}/rules/${ARCHIVE_NAME} directly. It must
      # be in `/rules/`, because it's what ensure Rudder that the archive content is synchronized with the files under
      # `../rules/cfengine-community/`
      /usr/bin/tar -cjf ${ARCHIVE_PATH}/${ARCHIVE_NAME}.part --mode=go=-rwx --owner=0 --group=0 --transform "s|^cfengine-community|policies_next|" cfengine-community
      mv ${ARCHIVE_PATH}/${ARCHIVE_NAME}.part ${ARCHIVE_PATH}/${ARCHIVE_NAME}

      # enforce permissions
      chown root:rudder-policy-reader ${ARCHIVE_PATH}/${ARCHIVE_NAME} || true
      ;;

    *)
      #do nothing for other agent type
      exit 0
    ;;
  esac
fi
```

## Part 2 : Setup workspace development with IntelliJ and Maven 

Several steps above require the webapp to be running in development mode.

This needs `maven` to be installed, and the right configuration to start it from IntelliJ where code can be edited and hot-reloaded.

This part covers specific configuration for them.

### Install plugin from marketplace

Plugins that are needed:
- for running the Jetty webapp development: [JettyRunner](https://plugins.jetbrains.com/plugin/7505-idea-jetty-runner)
- for supporting programming languages:
  - [Scala](https://plugins.jetbrains.com/plugin/1347-scala)
  - [Elm Language](https://plugins.jetbrains.com/plugin/27831-elm-language)


### Import Rudder project


Rudder project is composed of an `elm` frontend and a `scala` backend made of a webapp and other modules. 
The `elm` framework dependencies are managed by `npm`, see the `package.json` file while backend dependencies are managed with `maven`. So there is no need to install `elm` and `scala` because this will be done at the build.
The application runs on `jetty` a web server.

1. Import your own forked rudder repository (for example):
```
git clone git@github.com:<gituser>/rudder.git
```

2. In IntelliJ : _Import Project or File -> New -> Module from existing sources_
and choose `/rudder/webapp/sources/rudder` or you can choose only the modules that you need (compliance will be faster)
Then select "Import Module from external model" and go for Maven
![Import all the Rudder's modules](select_modules.png)

### Local configuration for rudder in dev mode

In order to run rudder locally with jetty, you will need to create a `users.xml` file. This file contains the user credentials that can be used to be log into the webapp, as well as the user permissions of each user.
You may put this file wherever you choose ; for instance, you can put it in `rudder-tests/dev/users.xml`.
The configuration below will create an administrator user with username `admin` and password `admin`. Copy and paste this configuration into your `users.xml` file.

```
<authentication hash="argon2id" case-sensitivity="true">
    <!-- this is a bcrypt password but you can use an argon2id password starting from 9.0 -->
    <!-- user-name=admin, password=admin -->
    <user name="admin" password="$2a$12$bW.RsmvUn8nCUsh2bfwAe.ZntUVVNBv0siVDoG94Q7rpQlO46wjiS" permissions="administrator" />
</authentication>
```

### Setup Run configuration

You will need version **11 or higher** of jetty-runner. Download the .jar here : https://repo1.maven.org/maven2/org/eclipse/jetty/jetty-runner/

In IntelliJ, select _Run -> Edit Configuration -> add a new configuration_ and choose Jetty Runner
- Jetty Runner Folder : path of the jetty-runner .jar
- Module : <all modules>
- Path : `/rudder`
- WebApp Folder :
```
<workspace>/rudder/webapp/sources/rudder/rudder-web/src/main/webapp
```
- Classes Folder :
```
<workspace>/rudder/webapp/sources/rudder/rudder-web/target/classes
```
- Runs on Port : 8080
- VM Args :
```
-DrjrDisableannotation=true -Drun.mode=production -XX:MaxMetaspaceSize=360m -Xms256m -Xmx2048m -XX:-UseLoopPredicate -XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:+UseStringDeduplication -Drudder.configFile=<workspace>/rudder-tests/dev/configuration.properties -Drudder.authFile=<workspace>/rudder-tests/dev/users.xml
```
> Note: `-Drun.mode` values : `production`, `development`

> Beware, replace `<user>`


When the jetty runner starts, there is an error about the relay because in development mode there is no relay nor agent. So please ignore the following error log: 
```
[2025-10-07T15:45:31+0200] WARNING Failed to execute shell command from Rudder: error=2, No such file or directory
2025-10-07 15:45:31+0200 ERROR com.normation.rudder.services.policies.WriteNodeCertificatesPemImpl - Unexpected: Error when executing reload command '/opt/rudder/bin/rudder relay reload -p' after writing node certificates file. Command output: code: -2147483648

``` 
> Note: see jetty configuration in production mode (for rudder 8.3) : https://docs.rudder.io/reference/8.3/reference/jetty_server_configuration.html

If you are using JRebel add these following arguments :
```
-noverify -Drebel.lift_plugin=true -Drebel.spring_plugin=false -noverify -agentpath:<jrebel's path directory>/lib/libjrebel64.so
```

### Setup Module and sources
In IntelliJ : _File -> Project Structure -> Project settings_

- Make sure that the Project java SDK is at least at version 8, same for Project language level
![SDK Setting](SDK_setup.png)
- In `Modules`, make sure that the language level of each module is set to 8 or above
- For every module, mark src/main/Scala as `Source Folder`
![Example of project's structure sources setup](project_structure.png)
- Setup display format file manager
![Recommended options to display files in project tree](settings_filer.png)


### Install maven dependencies

#### XML Settings File
Use the template [here](settings.xml) (copy it from your local clone of the `rudder` repo) and create `~/.m2/settings.xml` and replace ` <localRepository>[PATH TO .m2 DIRECTORY]</localRepository>` line by the path to this directory.\
Do so manually or replace `<user>` by the actual user of the machine and use the following command:
```bash
cp rudder/contributing/settings.xml /home/<user>/.m2/settings.xml
sed -i "s/\[PATH TO \.m2 DIRECTORY\]/\/home\/<user>\//g" /home/<user>/.m2/settings.xml
```
> If **you are in the Rudder's Organization** and need to publish artifacts: neither the repository URL nor the token is written in `settings.xml`. The deploy profiles and the `<server>` entries read them from the `REPOSILITE_URL` (internal repository URL, see the internal documentation), `REPOSILITE_TOKEN_NAME` and `REPOSILITE_TOKEN` environment variables, to set at call time, the token from your password manager, for example:
>
> ```
> REPOSILITE_URL=<internal repository URL> \
> REPOSILITE_TOKEN_NAME=<token name> \
> REPOSILITE_TOKEN="$(secret-tool lookup service reposilite user <token name>)" \
> mvn deploy -P rudder-deploy
> ```
>
> Use `-P rudder-private-deploy` for private artifacts. Licensed plugin builds (`make licensed`) need only `REPOSILITE_URL` and the VPN: the `rudder-private-repositories` profile is active when `REPOSILITE_URL` is set, and the private repositories allow anonymous reads. Do not put the token on the command line (`-D` or in the URL): the command line is visible to every user of the machine (`ps`), and Maven prints repository URLs in its logs. When a variable is unset, Maven sends the literal `${env.…}` and the repository answers 401.

#### Import dependencies
To import dependencies that Rudder use you will have to run :
```
mvn clean install
```
Inside `rudder/webapp/sources/`.
> Note:  rudder-code, rudder-web, rudder-rest, rudder-templates, rudder-templates-cli

> Note: It can take several minutes to download all necessary dependencies.


### Set up the build script
The webapp module contains a script to build the project, located at `src/main/build.sh`.
Running this script requires npm, as well as some node dependencies.

Follow the official instructions to [install nodejs](https://nodejs.org/en/download) on your system.

Then, run the ``src/main/build.sh` script, the first time it will initialize dependencies in the rudder-web module itself.

To watch over changes in SCSS, Elm and JS files (also works in plugins), simply pass the `--watch` option.


### Set up the Elm plugin
The Elm Language plugin requires several paths to Elm toolchain binaries, that are available in node dependencies once the build script has run.

Open the IDE settings of the plugin, it should be able to auto-discover them:
![Elm plugin configuration](elm.png)

It shows an error when the toolchain cannot be found.

You will need to load the `elm.json` file for the main project (`rudder/rudder-web/src/main/elm/elm.json`), and for each plugin.


## Setup technique editor

Clone rudder repository, if not already done

```
sudo ln -s <Workspace>/rudder/policies/lib /usr/share/ncf
mkdir -p /var/rudder/configuration-repository/ncf 
mkdir -p /var/rudder/ncf/common/
cp <Workspace>/rudder/policies/lib/tree/* /var/rudder/ncf/common/
sudo chown <user>:rudder -R /var/rudder/ncf
```

```
ls -lsh /usr/share/ | grep ncf
0 lrwxrwxrwx    1 root root   43 Mar  6 11:06 ncf -> <Workspace>/rudder/policies/lib
```

Setup apache configuration:

* Install apache (httpd or apache2 depending on your system)

* Run the following commands

Commands for fedora (with httpd) :
```
cp <path/to/rudder/repo>/contributing/rudder.conf /etc/httpd/conf.d/
sed -i "s#<pathToncfRepo>#<path/to/ncf/repo>#" /etc/httpd/conf.d/rudder.conf
service httpd restart
```

Commands for deb systems (with apache2) :
```
cp <path/to/rudder/repo>/contributing/rudder.conf /etc/apache2/conf-available/
sed -i "s#<pathToncfRepo>#<path/to/ncf/repo>#" /etc/apache2/conf-available/rudder.conf
service apache2 restart
```

## Running Rudder

**Congratulation** the process is over !   
You can now compile and run Rudder in IntelliJ !   
You can access the application by running it from IntelliJ. The url is:
##### http://localhost/rudder
> Warning : make sure your development's environment is running before running Rudder. `./rtf platform setup <env's name>` in rudder-test directory. Otherwise you will get errors in IntelliJ's console.


Let's code ! :rocket:

#### Running rudder in production mode

Some use cases need an environment close to the production. For instance, if you test a feature that need an interaction with agent it won't be possible in dev mode. There are no communication possible between the dev server and any agents.
The way to test in such case is to setup a vm in production mode, implement locally your changes, build a war and upload the war on the server you just setup.


Build the war with
```
mvn clean package
```
Then see the target directory
```
ls <Workspace>/rudder/webapp/sources/rudder/rudder-web/target
classes                       rudder-web-8.3.5-SNAPSHOT              surefire-reports
classes.-287291424.timestamp  rudder-web-8.3.5-SNAPSHOT-classes.jar  test-classes
generated-sources             rudder-web-8.3.5-SNAPSHOT-tests.jar    test-classes.64873501.timestamp
generated-test-sources        rudder-web-8.3.5-SNAPSHOT.war
maven-status                  specs2-reports
```
The war generated is named `rudder-web-8.3.5-SNAPSHOT.war` in this example.

Copy the war in the vbox server
```
cd <workspace>/rudder-tests
vagrant upload <workspace>/rudder/webapp/sources/rudder/rudder-web/target/rudder-web-8.3.5-SNAPSHOT.war <env-name>_server
```

Connect to the vbox and put the war in the share directory and restart the service `rudder-jetty`
```
vagrant ssh <env-name>_server
sudo su
mv rudder-web-8.3.5-SNAPSHOT.war /opt/rudder/share/webapps/
cd /opt/rudder/share/webapps/
mv rudder.war rudder.war.save
mv rudder-web-8.3.5-SNAPSHOT.war rudder.war
systemctl restart rudder-jetty
```
Get the ip of the server by running `ip a` and check the change in the browser for instance: `http://192.168.49.2` (user admin/admin)

#### Using rudder plugins in dev mode

You can clone a plugin then run `make generate-pom` to generate the pom.xml then import the generated pom in intellij. Once the plugin is imported and jetty runner restarted the plugin will be available in the local rudder webapp.

The plugin management page can be stubbed using the property `rudder.package.cmd=/opt/rudder/bin/rudder-package` in order to use a fake binary rudder-package.


#### Testing rudder in production mode

Some use cases require an environment in production mode, like ticket validation for instance. Run an environment matching the ticket. Validating ticket require to install a vm with rudder in the same version required in the ticket. 

If a pull request is merged recently, then you need to test on a SNAPSHOT version, and you need to wait the next nightly build after the merge. Make sure you're using the last nightly build. You can check the date of the last logs `/var/log/rudder/webapp/webapp.log` and if you need to update to the last version you can run `apt update && apt install rudder-server` from the vbox server.
Example of configuration using nightly versions :
```
{
"default": { "rudder-version": "8.3-nightly", "system": "debian12", "inventory-os": "debian" },
"server":  { "rudder-setup": "server" }
}
```

See the versions of rudder here https://repository.rudder.io/

#### Testing rudder api

- setup the environment with the right rudder version
- you need to use a system token, there is dedicated cURL header file : -H @/var/rudder/run/api-token-header with full admin access
- import the required plugins in intellij
- execute some `curl` command

Example of curl command :
```
curl -k https://localhost:<port>/rudder/api/latest/systemUpdate/targets \
        -H @/var/rudder/run/api-token-header
        -H 'Content-Type:application/json' \
        -d '[]'
```

#### Documentation
If you want to learn how to use Rudder and its web interface, consult the documentation here : https://docs.rudder.io/reference/5.0/usage/web_interface.html :shipit:

#### Contributions
If you want to submit your code, please feel to contribute by following the [code submit process](https://github.com/Normation/rudder/blob/master/CONTRIBUTING.md), we would be happy to review your code and see new contributors join the boat! :heart:

#### Bug reports
If you detect any bugs in the application please feel free to report it by signing up here if you don't have already an account: https://issues.rudder.io/ :bug:

#### Community
If you want to discuss Rudder or ask for help, you can join our Gitter : https://gitter.im/normation/rudder :speech_balloon:


## Hotswap agent setup (Recommended)

Setting up Hotswap agent allows code changes to be instantly reloaded in the webapp, without stopping and re-running it. The setup process is described below.

* Download a _JBR with JCEF_  version of [JetBrainsRuntime](https://github.com/JetBrains/JetBrainsRuntime). Choose a Java version that is supported by Rudder (e.g. 17 or 21).
* Untar the archive : `tar -xzvf jbr_jcef-x.y.z.os.version.tar.gz`
* In IntelliJ, select _File -> Project Structure -> SDKs_. Click on the `+` button to add a new SDK, and choose the root `jbr_jcef` directory.
* In _Project Structure_, go to the _Project_ tab. In the SDK field, choose the `jbr_jcef` sdk.
* In _Run -> Edit Configurations_ , select your existing jetty configuration. Add the following VM arguments : 

```
-XX:+AllowEnhancedClassRedefinition 
-XX:HotswapAgent=fatjar
```

* Download the [hotswap-agent .jar](https://github.com/HotswapProjects/HotswapAgent/releases/download/1.4.2-SNAPSHOT/hotswap-agent-1.4.2-SNAPSHOT.jar) 
* Run the following commands to link it to the sdk :
```
cd jbr_jcef-21.0.3-linux-x64-b458.1/lib
mkdir hotswap
cd hotswap
ln -s ../../hotswap-agent-1.4.2-SNAPSHOT.jar ./hotswap-agent.jar
```
* Download the [hotswap-agent.properties file](https://github.com/HotswapProjects/HotswapAgent/raw/master/hotswap-agent-core/src/main/resources/hotswap-agent.properties) in your `rudder/webapp/sources/rudder/rudder-web/src/main/resources` directory.
* Edit the parameters in the `hotswap-agent.properties` file :
```
autoHotswap=true
disabledPlugins=Spring,AnonymousClassPatch,Hibernate,HibernateJakarta,Hibernate3,Hibernate3JPA,SpringBoot,Jersey1,Jersey2,Tomcat,ZK,Logback,MyFaces,Mojarra,Omnifaces,ELResolver,WildFlyELResolver,OsgiEquinox,Owb,OwbJakarta,WebObjects,Weld,WeldJakarta,JBossModules,ResteasyRegistry,Deltaspike,GlassFish,Weblogic,Vaadin,Wicket,CxfJAXRS,FreeMarker,Undertow,MyBatis,IBatis,Thymeleaf,Velocity

LOGGER=info
LOGGER.org.hotswap.agent.plugin.spring=warning
```

* Re-run jetty.

You're all set ! From now on, you only need to click _Build -> Rebuild project_ (or only a specific module) in order to reload your changes while the webapp is running.

## Plugin installation (Optional)

You may wish to test a plugin in the Rudder webapp in development mode. The plugin installation process is described below.

### Download and build

Clone the `rudder-plugins` repo into your workspace.
Make sure your local clones of `rudder` and `rudder-plugins` are on the same branch, e.g. `branches/rudder/9.0`.

Build the `plugins-common` module :
```
<workspace>/rudder-plugins$ make generate-all-pom
<workspace>/rudder-plugins$ cd plugins-common
<workspace>/rudder-plugins/plugins-common$ make
```

Each plugin has a dedicated directory. Build the plugin(s) you want to import :
```
<workspace>/rudder-plugins/$ cd <plugin-name>
<workspace>/rudder-plugins/<plugin-name>$ make
```

> _NOTE :_ The plugin must be built prior to importing it in IntelliJ. The `make` step generates the `pom.xml` file of the module.

### Import the plugin module in intelliJ

In IntelliJ, Select _File -> Project structure -> Modules_. Click on the `+` button and select `Import module`.
In the text field, paste the path of the `pom.xml` file at the root of the plugin's module, i.e. `<workspace>/rudder-plugins/<plugin-name>/pom.xml`, and click _OK_.
You should now see the module `plugin-name` appear in the _Project_ tab, alongside the `rudder` module.

### Testing

In the Maven tab of IntelliJ, click _Reload all Maven projects_, and restart the webapp.
You should now be able to use the plugin in your local Rudder instance.

### Notes

This process is mostly identical in case you want to import a private plugin. In that case, you will need to clone the private plugins repo and follow the installation instructions, as well as build the `plugins-common-private` module.
Some plugins may require additional installation steps in order to work properly (e.g. the `security-benchmarks` plugin), in which case these steps should be documented in the root directory of the plugin's source code.

## rudder and rudderc installation (Optional)

While browsing the webapp, you may notice some error notifications. This is normal, since the Rudder software is supposed to be installed in your server VM, rather than your host machine.
In order to reduce the amount of redundant error notifications and error logs in IntelliJ, you may want to copy some files from your server VM.
Most error notifications are due to the absence of the `/opt/rudder/bin/rudder` and `/opt/rudder/bin/rudderc` binaries.

Get the private SSH key path and hostname of your `<env-name>_server` VM with :
```
<workspace>/rudder-tests$ vagrant ssh-config
```

Copy the `rudder` and `rudderc` binaries (replace `<private/key/path>` and `<hostname>` with the values from the previous command) :
```
<workspace>/rudder-tests$ scp -i <private/key/path> -P 2222 vagrant@<hostname>:/opt/rudder/bin/rudder /opt/rudder/bin/rudder
<workspace>/rudder-tests$ scp -i <private/key/path> -P 2222 vagrant@<hostname>:/opt/rudder/bin/rudderc /opt/rudder/bin/rudderc
```

You can copy other files from your server VM as needed.
