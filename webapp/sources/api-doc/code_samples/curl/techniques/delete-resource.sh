curl --header "X-API-Token: yourToken" --request DELETE 'https://rudder.example.com/rudder/api/latest/techniques/userManagement/6.0/resources?resourceName=readme'

# To delete a directory with all its content (files and sub-directories, recursively)
curl --header "X-API-Token: yourToken" --request DELETE 'https://rudder.example.com/rudder/api/latest/techniques/userManagement/6.0/resources?resourceName=some-root-directory'
